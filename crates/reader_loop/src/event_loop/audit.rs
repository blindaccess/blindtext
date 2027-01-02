mod action;
mod commands;
mod focus;
mod incremental;
mod origin_state;
mod publication;
mod render;
mod response;
mod search;
mod structural;
mod web_navigation;
mod web_positions;

use crate::applications::RequestWindowReview;
use crate::applications::{AppQueries, Batch};
use accessible_mirror::navigation_target::web_document;
use domain::{
    ObjectId, ReaderCommand, ReferenceObject, ReviewCursor, ReviewRows, ReviewSearch, ReviewUnit,
};
use messages::screen_reader::ReviewNotice;

pub(super) use self::action::ReviewAction;
use self::focus::FocusExchange;
use self::incremental::ReviewExpansion;
use self::origin_state::AuditOrigin;
pub(super) use self::render::RestOfUnit;
pub(super) use self::response::AuditResponse;
pub(super) use self::structural::StructuralNavigation;
pub(super) use self::web_navigation::WebNavigation;
pub(super) use self::web_positions::WebPositions;
use self::web_positions::{SavedWebPosition, WebReviewIdentity};
use super::ReaderLoop;
use super::desk::{Answer, Desk};
use application_layer::{
    queries::{AskedReview, EventBatch, ReviewFocusQueries, ReviewQueries, StateReview},
    reading_place::ReadingPlace,
    review_changes::ReviewChanges,
    web_context::WebContext,
};

/// The review of the window or page of the focus, the elements of the page and the place where each one was
/// left.
#[derive(Default)]
pub(super) struct Review {
    pub(super) view: Option<ReviewFlat>,
    pub(super) structure: StructuralNavigation,
    pub(super) positions: WebPositions,
    pub(super) web: WebNavigation,
}

pub(super) struct ReviewFlat {
    request: RequestWindowReview,
    rows: ReviewRows,
    cursor: ReviewCursor,
    last_unit: ReviewUnit,
    search_query: Option<String>,
    origin_state: AuditOrigin,
    web_document: Option<ObjectId>,
    place: ReadingPlace,
    web_identity: Option<Box<WebReviewIdentity>>,
    response: Option<AuditResponse>,
    focus_exchange: Option<Box<FocusExchange>>,
    stale_item: bool,
    web_context: WebContext,
    expansion: ReviewExpansion,
    unplaced: Option<ObjectId>,
    /// The last jump had no lines, so the cursor is still in the place of before.
    misplaced: bool,
    returning: Option<SavedWebPosition>,
    rest_of_unit: Option<RestOfUnit>,
}

impl ReviewFlat {
    // Retry through the ordinary discovery path when nearby text is unavailable.
    fn retry_full_review(&mut self, service: &AppQueries, status: StateReview) -> bool {
        if status != StateReview::FailedAttempt || !self.request.nearby_only() {
            return false;
        }
        let Some(request) = service.request_document_review(self.request.origin()) else {
            return false;
        };
        self.request = request;
        true
    }

    // Regroups the fragments and recovers the provider's point that was under the cursor. Tells whether the
    // cursor is still in its place.
    fn update_rows(&mut self, saved: Option<SavedWebPosition>) -> bool {
        self.returning = saved;
        let previous = self.cursor.source_position(&self.rows);
        let line = self.cursor.bookmark(&self.rows);
        self.rows = match self.origin_state {
            AuditOrigin::WebDocument => {
                ReviewRows::from_document_fragments(self.request.document_fragments())
            }
            _ => ReviewRows::from_fragments(self.request.fragments()),
        };
        self.cursor.refresh(&self.rows);
        let restored = previous.is_some_and(|point| self.cursor.locate_source(&self.rows, point))
            || self.returns_to_saved(saved)
            || line.is_some_and(|line| self.cursor.locate_bookmark(&self.rows, line));
        if restored {
            self.returning = None;
        } else if let Some(point) = saved.map_or(previous, |saved| saved.point) {
            self.returning =
                self.returning
                    .or(self.web_document.map(|document| SavedWebPosition {
                        document,
                        point: previous,
                        page: None,
                        bookmark: line,
                    }));
            // The first lines are only those around the focus, so read around the saved place.
            self.wait_for(point.object);
        }
        // Only the first lines start at the focused object. Later ones stay at their height.
        if !restored && line.is_none() {
            self.cursor.locate_object(&self.rows, self.request.anchor());
        }
        restored
    }

    // Tell whether an answer or an exchange with the focus is still on its way.
    fn busy(&self) -> bool {
        self.response.is_some() || self.focus_exchange.is_some()
    }

    // Go to the saved place of a page, if its lines are already here.
    fn returns_to_saved(&mut self, saved: Option<SavedWebPosition>) -> bool {
        saved.is_some_and(|saved| saved.locate(&mut self.cursor, &self.rows))
    }
}

impl Review {
    // Answers an order about the elements of the page or about the open view.
    fn execute(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        command: ReaderCommand,
    ) -> Option<Answer> {
        use domain::ReaderCommand::{
            CarryTheFocusTOTheReview, CarryTheReviewToTheFocus, ReadLineCurrent, SearchReviewNext,
            SearchReviewPrevious, ToggleTheReviewFlat,
        };
        // the line where the user is, without having to open the review first
        let command = if command == ReadLineCurrent && self.view.is_none() {
            CarryTheReviewToTheFocus
        } else {
            command
        };
        if let Some(answer) = self.execute_structural_command(desk, focus, command) {
            return Some(answer);
        }
        Some(match command {
            ToggleTheReviewFlat => self.toggle_audit(desk, focus),
            CarryTheReviewToTheFocus => self.align_review_with_focus(desk, focus),
            CarryTheFocusTOTheReview => self.focus_reviewed_text(desk),
            SearchReviewNext => self.search_review(desk, ReviewSearch::Next),
            SearchReviewPrevious => self.search_review(desk, ReviewSearch::Previous),
            _ => self.read_review(desk, ReviewAction::from_command(command)?),
        })
    }

    pub(super) fn toggle_audit(&mut self, desk: &mut Desk, focus: Option<ObjectId>) -> Answer {
        self.close_departed_review(desk, focus);
        let cause = desk.new_cause();
        if self.view.is_some() {
            self.discard_audit(desk);
            return desk.say(ReviewNotice::Inactive.text(desk.language), cause);
        }
        self.open_audit(desk, AuditResponse::Activate(cause))
    }

    // Opens the window of the focused object and discards the queries of the previous view.
    fn open_audit(&mut self, desk: &mut Desk, response: AuditResponse) -> Answer {
        self.open_audit_in_scope(desk, response, None)
    }

    // Prepares the requested view on the focus that is still current.
    fn open_audit_in_scope(
        &mut self,
        desk: &mut Desk,
        response: AuditResponse,
        scope: Option<AuditOrigin>,
    ) -> Answer {
        self.discard_audit(desk);
        let accessible_object = ReferenceObject {
            sender: desk.bus.as_str(),
            path: desk.path.as_str(),
        };
        let Some(origin_state) =
            scope.or_else(|| AuditOrigin::from_focus(desk.live.service_ref(), accessible_object))
        else {
            return announce_missing_review(desk, response);
        };
        let service = desk.live.service_ref();
        let Some(request) = origin_state.request(service, accessible_object) else {
            return announce_missing_review(desk, response);
        };
        let web_document = web_document(service.mirror(), request.anchor());
        let place = ReadingPlace::of(service.mirror(), request.anchor());
        let web_identity = web_document
            .filter(|_| origin_state == AuditOrigin::WebDocument)
            .and_then(|document| WebReviewIdentity::start(desk.live.service(), document));
        let expansion = ReviewExpansion::for_request(&request);
        self.view = Some(ReviewFlat {
            request,
            origin_state,
            rows: ReviewRows::default(),
            cursor: ReviewCursor::default(),
            last_unit: ReviewUnit::Line,
            search_query: None,
            web_document,
            place,
            web_identity,
            response: Some(response),
            focus_exchange: None,
            stale_item: false,
            web_context: WebContext::default(),
            expansion,
            unplaced: None,
            misplaced: false,
            returning: None,
            rest_of_unit: None,
        });
        Answer::Nothing
    }

    // Cancels the text and focus queries of the discarded review.
    pub(super) fn discard_audit(&mut self, desk: &mut Desk) {
        self.web.close();
        self.discard_structure(desk);
        let Some(mut audit) = self.view.take() else {
            return;
        };
        self.save_web_position(desk, &audit);
        if let Some(identity) = audit.web_identity.as_mut() {
            identity.cancel(desk.live.service());
        }
        desk.live.service().cancel_window_review(&mut audit.request);
        audit.expansion.cancel(desk.live.service());
        if let Some(mut exchange) = audit.focus_exchange.take() {
            desk.live
                .service()
                .cancel_review_focus(&mut exchange.request);
        }
    }

    // Marks the spans that changed while the review was open.
    pub(super) fn note_changes(&mut self, desk: &Desk, events: &Batch) {
        let Some(audit) = self.view.as_mut() else {
            return;
        };
        let service = desk.live.service_ref();
        let mirror = service.mirror();
        let sender = audit.request.origin().sender;
        let is_chromium = service
            .label_of(sender)
            .and_then(|label| label.toolkit())
            .is_some_and(|toolkit| toolkit.eq_ignore_ascii_case("chromium"));
        // The mirror already holds the final state of this batch.
        let mut changes = ReviewChanges::default();
        for (event, time) in events.told() {
            if is_chromium && !changes.accepts(&event, time) {
                continue;
            }
            audit.stale_item |= audit.request.note_event(mirror, &event);
            audit.expansion.note_event(mirror, &event);
        }
    }

    // Waits for the pending objects and presents the action on the ready rows.
    pub(super) fn advance(&mut self, desk: &mut Desk, focus: Option<ObjectId>) -> Answer {
        let Some(audit) = self.view.as_mut() else {
            return Answer::Nothing;
        };
        let identity_pending = audit
            .web_identity
            .as_mut()
            .is_some_and(|identity| identity.advance(desk.live.service()));
        let Some(response) = audit.response else {
            return Answer::Nothing;
        };
        if std::mem::take(&mut audit.stale_item) {
            if !audit.origin_is_current(desk.live.service_ref()) {
                self.discard_audit(desk);
                return announce_missing_review(desk, response);
            }
            desk.live
                .service()
                .refresh_window_review(&mut audit.request);
        }
        let current_status = desk
            .live
            .service()
            .advance_window_review(&mut audit.request);
        if current_status == StateReview::InProgress
            || (identity_pending && self.positions.has_saved_pages())
        {
            return Answer::Nothing;
        }
        if audit.retry_full_review(desk.live.service_ref(), current_status) {
            return Answer::Nothing;
        }
        self.publish_review(desk, focus, response, current_status)
    }

    // Schedules the action if the reviewed object needs a new query.
    pub(super) fn read_review(&mut self, desk: &mut Desk, action: ReviewAction) -> Answer {
        let cause = desk.new_cause();
        let Some(audit) = self.view.as_ref() else {
            return desk.say(ReviewNotice::Inactive.text(desk.language), cause);
        };
        if audit.busy() || audit.awaits_target() {
            return desk.say(ReviewNotice::InProgress.text(desk.language), cause);
        }
        if self.take_misplaced() {
            return desk.say(ReviewNotice::PlaceWithoutText.text(desk.language), cause);
        }
        self.release_structural_position(desk);
        let Some(audit) = self.view.as_mut() else {
            return Answer::Nothing;
        };
        audit.returning = None;
        let response = AuditResponse::ReadOut(cause, action);
        // An application may end without a last event about its text.
        if audit.stale_item || !audit.origin_is_current(desk.live.service_ref()) {
            audit.stale_item = true;
            audit.response = Some(response);
            return Answer::Nothing;
        }
        Answer::Review(response, None)
    }
}

// Reports the failure if the review was opened by keyboard.
fn announce_missing_review(desk: &mut Desk, response: AuditResponse) -> Answer {
    if let Some(cause) = response.missing_text() {
        return desk.say(ReviewNotice::WithoutText.text(desk.language), cause);
    }
    Answer::Nothing
}
