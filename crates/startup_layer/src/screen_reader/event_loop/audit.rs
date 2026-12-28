mod action;
mod changes;
mod focus;
mod incremental;
mod origin_state;
mod render;
mod response;
mod search;
mod structural;
mod web_context;
mod web_mode;
mod web_navigation;
mod web_positions;

use std::error::Error;
use std::fmt::Write as _;

use domain::{ObjectId, ReaderCommand, ReviewCursor, ReviewRows, ReviewSearch, ReviewUnit};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::navigation_target::web_document;
use infrastructure_atspi::service::{RequestWindowReview, ServiceMirror, StateReview};
use messages::screen_reader::ReviewNotice;

pub(super) use self::action::ReviewAction;
use self::focus::FocusExchange;
use self::incremental::ReviewExpansion;
use self::origin_state::AuditOrigin;
pub(super) use self::render::RestOfUnit;
use self::response::AuditResponse;
pub(super) use self::structural::StructuralNavigation;
pub(super) use self::web_navigation::WebNavigation;
pub(super) use self::web_positions::WebPositions;
use self::web_positions::{SavedWebPosition, WebReviewIdentity};
use super::ReaderLoop;
use super::reading_place::ReadingPlace;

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
    web_context: web_context::WebContext,
    expansion: ReviewExpansion,
    unplaced: Option<ObjectId>,
    returning: Option<SavedWebPosition>,
    rest_of_unit: Option<RestOfUnit>,
}

impl ReviewFlat {
    // Retry through the ordinary discovery path when nearby text is unavailable.
    fn retry_full_review(&mut self, service: &ServiceMirror, status: StateReview) -> bool {
        if status != StateReview::FailedAttempt || !self.request.nearby_only() {
            return false;
        }
        let Some(request) = service.request_document_review(self.request.origin()) else {
            return false;
        };
        self.request = request;
        true
    }

    // Regroups the fragments and recovers the provider's point that was under the cursor.
    fn update_rows(&mut self, saved: Option<SavedWebPosition>) {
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

impl ReaderLoop {
    // Sends the review orders to the active view and its actions.
    pub(super) fn execute_review_command(
        &mut self,
        command: ReaderCommand,
    ) -> Option<Result<(), Box<dyn Error>>> {
        use domain::ReaderCommand::{
            AppendItReviewedToTheClipboard, CarryTheFocusTOTheReview, CarryTheReviewToTheFocus,
            CopyItReviewed, ReadLineCurrent, SearchReviewClipboard, SearchReviewNext,
            SearchReviewPrevious, ToggleTheReviewFlat,
        };
        use infrastructure_wayland::coexistence::ClipboardEdit::{Append, Copy};
        // the line where the user is, without having to open the review first
        let command = if command == ReadLineCurrent && self.commands.audit.is_none() {
            CarryTheReviewToTheFocus
        } else {
            command
        };
        self.execute_structural_command(command).or_else(|| {
            let result = match command {
                ToggleTheReviewFlat => self.toggle_audit(),
                CarryTheReviewToTheFocus => self.align_review_with_focus(),
                CarryTheFocusTOTheReview => self.focus_reviewed_text(),
                CopyItReviewed => self.copy_reviewed_text(Copy),
                AppendItReviewedToTheClipboard => self.copy_reviewed_text(Append),
                SearchReviewClipboard => self.start_review_search(),
                SearchReviewNext => self.search_review(ReviewSearch::Next),
                SearchReviewPrevious => self.search_review(ReviewSearch::Previous),
                _ => self.read_review(ReviewAction::from_command(command)?),
            };
            Some(result)
        })
    }

    pub(super) fn toggle_audit(&mut self) -> Result<(), Box<dyn Error>> {
        self.close_departed_review();
        let cause = self.audit_cause();
        if self.commands.audit.is_some() {
            self.discard_audit();
            return self.say_review_notice(ReviewNotice::Inactive, cause);
        }
        self.open_audit(AuditResponse::Activate(cause))
    }

    // Opens the window of the focused object and discards the queries of the previous view.
    fn open_audit(&mut self, response: AuditResponse) -> Result<(), Box<dyn Error>> {
        self.open_audit_in_scope(response, None)
    }

    // Prepares the requested view on the focus that is still current.
    fn open_audit_in_scope(
        &mut self,
        response: AuditResponse,
        scope: Option<AuditOrigin>,
    ) -> Result<(), Box<dyn Error>> {
        self.discard_audit();
        let accessible_object = ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        };
        let Some(origin_state) =
            scope.or_else(|| AuditOrigin::from_focus(self.live.service_ref(), accessible_object))
        else {
            return self.announce_missing_review(response);
        };
        let service = self.live.service_ref();
        let Some(request) = origin_state.request(service, accessible_object) else {
            return self.announce_missing_review(response);
        };
        let web_document = web_document(service.mirror(), request.anchor());
        let place = ReadingPlace::of(service.mirror(), request.anchor());
        let web_identity = web_document
            .filter(|_| origin_state == AuditOrigin::WebDocument)
            .and_then(|document| WebReviewIdentity::start(self.live.service(), document));
        let expansion = ReviewExpansion::for_request(&request);
        self.commands.audit = Some(ReviewFlat {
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
            web_context: web_context::WebContext::default(),
            expansion,
            unplaced: None,
            returning: None,
            rest_of_unit: None,
        });
        Ok(())
    }

    // Cancels the text and focus queries of the discarded review.
    pub(super) fn discard_audit(&mut self) {
        self.commands.web_navigation.close();
        self.discard_structure();
        let Some(mut audit) = self.commands.audit.take() else {
            return;
        };
        self.save_web_position(&audit);
        if let Some(identity) = audit.web_identity.as_mut() {
            identity.cancel(self.live.service());
        }
        self.live.service().cancel_window_review(&mut audit.request);
        audit.expansion.cancel(self.live.service());
        if let Some(mut exchange) = audit.focus_exchange.take() {
            self.live
                .service()
                .cancel_review_focus(&mut exchange.request);
        }
    }

    // Marks the spans that changed while the review was open.
    pub(super) fn handle_audit_changes(&mut self) {
        let Some(audit) = self.commands.audit.as_mut() else {
            return;
        };
        let service = self.live.service_ref();
        let mirror = service.mirror();
        let sender = audit.request.origin().sender;
        let is_chromium = service
            .label_of(sender)
            .and_then(|label| label.toolkit())
            .is_some_and(|toolkit| toolkit.eq_ignore_ascii_case("chromium"));
        // The mirror already holds the final state of this batch.
        let mut changes = changes::ReviewChanges::default();
        for (event, _, time) in self.verification_batch.displayable_with_time() {
            if is_chromium && !changes.accepts(&event, time) {
                continue;
            }
            audit.stale_item |= audit.request.note_event(mirror, &event);
            audit.expansion.note_event(mirror, &event);
        }
    }

    // Waits for the pending objects and presents the action on the ready rows.
    pub(super) fn advance_review(&mut self) -> Result<(), Box<dyn Error>> {
        self.advance_focus_exchange()?;
        self.advance_rest_of_unit()?;
        let Some(audit) = self.commands.audit.as_mut() else {
            return Ok(());
        };
        let identity_pending = audit
            .web_identity
            .as_mut()
            .is_some_and(|identity| identity.advance(self.live.service()));
        let Some(response) = audit.response else {
            return Ok(());
        };
        if std::mem::take(&mut audit.stale_item) {
            if !audit.origin_is_current(self.live.service_ref()) {
                self.discard_audit();
                return self.announce_missing_review(response);
            }
            self.live
                .service()
                .refresh_window_review(&mut audit.request);
        }
        let current_status = self
            .live
            .service()
            .advance_window_review(&mut audit.request);
        if current_status == StateReview::InProgress
            || (identity_pending && self.commands.web_positions.has_saved_pages())
        {
            return Ok(());
        }
        if audit.retry_full_review(self.live.service_ref(), current_status) {
            return Ok(());
        }
        audit.response = None;
        audit.update_rows(self.commands.web_positions.restore_for(
            audit,
            response,
            self.live.service_ref().mirror(),
        ));
        if audit.rows.get(0).is_none() {
            return self.give_up_review(response);
        }
        audit.expand_partial(current_status);
        self.finish_review(response, current_status)
    }

    // Leave a view without a line. A page that is still loading is asked again.
    fn give_up_review(&mut self, response: AuditResponse) -> Result<(), Box<dyn Error>> {
        self.discard_audit();
        if matches!(response, AuditResponse::Prime(_)) {
            self.commands.web_navigation.schedule_retry();
        }
        self.announce_missing_review(response)
    }

    // The link with the focus queries the position when the view is ready.
    fn finish_review(
        &mut self,
        response: AuditResponse,
        status: StateReview,
    ) -> Result<(), Box<dyn Error>> {
        match response {
            AuditResponse::Prime(_) | AuditResponse::FollowFragment(_) => Ok(()),
            AuditResponse::FollowFocus(cause) => self.review_focused_caret(cause),
            AuditResponse::FocusReviewed(cause) => self.focus_reviewed_position(cause),
            AuditResponse::Search(cause, movement) => self.find_in_review(movement, cause),
            _ => {
                let notice = response.notice(status);
                let language = self.voice.language();
                self.say_review(response, notice.map(|notice| notice.text(language)))
            }
        }
    }

    // Schedules the action if the reviewed object needs a new query.
    pub(super) fn read_review(&mut self, action: ReviewAction) -> Result<(), Box<dyn Error>> {
        let cause = self.audit_cause();
        let Some(audit) = self.commands.audit.as_ref() else {
            return self.say_review_notice(ReviewNotice::Inactive, cause);
        };
        if audit.busy() || audit.awaits_target() {
            return self.say_review_notice(ReviewNotice::InProgress, cause);
        }
        self.release_structural_position();
        let Some(audit) = self.commands.audit.as_mut() else {
            return Ok(());
        };
        audit.returning = None;
        let response = AuditResponse::ReadOut(cause, action);
        // An application may end without a last event about its text.
        if audit.stale_item || !audit.origin_is_current(self.live.service_ref()) {
            audit.stale_item = true;
            audit.response = Some(response);
            return Ok(());
        }
        self.say_review(response, None)
    }

    // Copy what was heard, also if the page changed since then, while its origin is there.
    pub(super) fn reviewed_text(&self) -> Option<&str> {
        let audit = self.commands.audit.as_ref()?;
        if audit.busy()
            || audit.awaits_target()
            || !audit.origin_is_current(self.live.service_ref())
        {
            return None;
        }
        audit
            .cursor
            .read(&audit.rows, audit.last_unit)
            .filter(|text| !text.trim().is_empty())
    }

    fn audit_cause(&mut self) -> u32 {
        self.origin_state.of_source(self.indicator.now_ns())
    }

    // Say what the review is doing in the language of the session.
    fn say_review_notice(
        &mut self,
        notice: ReviewNotice,
        cause: u32,
    ) -> Result<(), Box<dyn Error>> {
        self.announce_audit_state(notice.text(self.voice.language()), cause)
    }

    fn announce_audit_state(&mut self, notice: &str, cause: u32) -> Result<(), Box<dyn Error>> {
        self.phrase.clear();
        let _ = self.phrase.write_str(notice);
        self.say_response_command(cause)
    }

    // Reports the failure if the review was opened by keyboard.
    fn announce_missing_review(&mut self, response: AuditResponse) -> Result<(), Box<dyn Error>> {
        if let Some(cause) = response.missing_text() {
            self.say_review_notice(ReviewNotice::WithoutText, cause)?;
        }
        Ok(())
    }
}
