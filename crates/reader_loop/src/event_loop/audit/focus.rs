//! Synchronizes the two points through explicit review commands.

use crate::applications::RequestReviewFocus;
use accessible_mirror::navigation_target::web_document;
use application_layer::queries::{
    AskedReview, ReviewFocusCall, ReviewFocusQueries, ReviewFocusReply,
};
use domain::{ObjectId, ReferenceObject, ReviewCursor, ReviewPoint};
use messages::screen_reader::{ReviewFocusNotice, ReviewNotice};

use super::super::desk::{Answer, Desk};
use super::{AuditOrigin, AuditResponse, Review, ReviewAction, ReviewFlat};

#[derive(Clone, Copy)]
enum FocusPlan {
    Read,
    Grab(i32),
    Set(i32),
}

pub(super) struct FocusExchange {
    pub(super) request: RequestReviewFocus,
    target: ObjectId,
    plan: FocusPlan,
    cause: u32,
}

impl Review {
    // Arms the review of the object that has focus and queries its cursor.
    pub(in super::super) fn align_review_with_focus(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
    ) -> Answer {
        let cause = desk.new_cause();
        let document =
            focus.and_then(|focus| web_document(desk.live.service_ref().mirror(), focus));
        let Some(audit) = self.view.as_mut().filter(|audit| {
            audit.origin_state == AuditOrigin::WebDocument && audit.web_document == document
        }) else {
            return self.open_audit(desk, AuditResponse::FollowFocus(cause));
        };
        // The review of this page stays open and only moves its cursor.
        if audit.busy() {
            return desk.say(ReviewNotice::InProgress.text(desk.language), cause);
        }
        if audit.stale_item {
            audit.response = Some(AuditResponse::FollowFocus(cause));
            return Answer::Nothing;
        }
        self.review_web_focus(desk, focus, cause)
    }

    // Tell once that the review is not where the last jump went. The next order starts from there.
    pub(super) fn take_misplaced(&mut self) -> bool {
        let audit = self.view.as_mut();
        audit.is_some_and(|audit| std::mem::take(&mut audit.misplaced))
    }

    // Copy what was heard, also if the page changed since then, while its origin is there.
    pub(in super::super) fn reviewed_text(&self, desk: &Desk) -> Option<&str> {
        let audit = self.view.as_ref()?;
        if audit.busy()
            || audit.awaits_target()
            || audit.misplaced
            || !audit.origin_is_current(desk.live.service_ref())
        {
            return None;
        }
        audit
            .cursor
            .read(&audit.rows, audit.last_unit)
            .filter(|text| !text.trim().is_empty())
    }

    // Move the review of a page to the focused object and read its line.
    fn review_web_focus(&mut self, desk: &mut Desk, focus: Option<ObjectId>, cause: u32) -> Answer {
        self.release_structural_position(desk);
        let Some((audit, focus)) = self.view.as_mut().zip(focus) else {
            return Answer::Nothing;
        };
        if audit.web_document == Some(focus) {
            audit.cursor = ReviewCursor::default();
            audit.forget_destinations();
        } else {
            audit.place_cursor(desk.live.service_ref().mirror(), focus);
        }
        if audit.awaits_target() {
            return desk.say(ReviewNotice::InProgress.text(desk.language), cause);
        }
        let notice = ReviewFocusNotice::AtFocus.text(desk.language);
        Answer::Review(
            AuditResponse::ReadOut(cause, ReviewAction::READ_LINE),
            Some(notice),
        )
    }

    // Moves focus to the review point if the scroll is still current.
    pub(in super::super) fn focus_reviewed_text(&mut self, desk: &mut Desk) -> Answer {
        let cause = desk.new_cause();
        let Some(audit) = self.view.as_ref() else {
            return desk.say(ReviewNotice::Inactive.text(desk.language), cause);
        };
        if audit.busy() || audit.awaits_target() {
            return desk.say(ReviewNotice::InProgress.text(desk.language), cause);
        }
        let is_stale = audit.stale_item;
        if self.take_misplaced() {
            return desk.say(ReviewNotice::PlaceWithoutText.text(desk.language), cause);
        }
        if is_stale {
            if let Some(audit) = self.view.as_mut() {
                audit.response = Some(AuditResponse::FocusReviewed(cause));
            }
            return Answer::Nothing;
        }
        self.focus_reviewed_position(desk, cause)
    }

    // Requests the focus and the cursor from the object under the review point.
    pub(super) fn focus_reviewed_position(&mut self, desk: &mut Desk, cause: u32) -> Answer {
        let Some(audit) = self.view.as_ref() else {
            return desk.say(ReviewNotice::Inactive.text(desk.language), cause);
        };
        // the new lines may not have the place yet, and another field may stand in its height
        if audit.awaits_target() {
            return desk.say(ReviewNotice::InProgress.text(desk.language), cause);
        }
        let Some(point) = audit.cursor.source_position(&audit.rows) else {
            return say_focus_notice(desk, ReviewFocusNotice::OutsideView, cause);
        };
        let Ok(offset) = i32::try_from(point.offset) else {
            return say_focus_notice(desk, ReviewFocusNotice::OutsideView, cause);
        };
        let mirror = desk.live.service_ref().mirror();
        let focused = mirror.id_of(desk.bus.as_str(), desk.path.as_str());
        let plan = if focused == Some(point.object) {
            FocusPlan::Set(offset)
        } else {
            FocusPlan::Grab(offset)
        };
        self.start_focus_exchange(desk, point.object, plan, cause)
    }

    // The line that the user chose is gone, and the one in its height may be of another field.
    pub(super) fn refuse_lost_place(&mut self, desk: &mut Desk, cause: u32) -> Answer {
        let is_on_its_way = (self.view.as_ref()).is_some_and(ReviewFlat::awaits_target);
        if is_on_its_way {
            return desk.say(ReviewNotice::InProgress.text(desk.language), cause);
        }
        say_focus_notice(desk, ReviewFocusNotice::PlaceGone, cause)
    }

    // Tell that the focus is in the review, unless the text of its line is another one by now.
    pub(super) fn tell_moved_focus(desk: &mut Desk, is_same_line: bool, cause: u32) -> Answer {
        if is_same_line {
            return say_focus_notice(desk, ReviewFocusNotice::Moved, cause);
        }
        desk.say(ReviewNotice::PartialView.text(desk.language), cause)
    }

    // Queries the cursor of the object that just opened the view.
    pub(super) fn review_focused_caret(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        cause: u32,
    ) -> Answer {
        let Some(audit) = self.view.as_ref() else {
            return Answer::Nothing;
        };
        if audit.origin_state == AuditOrigin::WebDocument {
            return self.review_web_focus(desk, focus, cause);
        }
        self.start_focus_exchange(desk, audit.request.anchor(), FocusPlan::Read, cause)
    }

    // Starts the exchange stage if the object still accepts review.
    fn start_focus_exchange(
        &mut self,
        desk: &mut Desk,
        target: ObjectId,
        plan: FocusPlan,
        cause: u32,
    ) -> Answer {
        let Some(audit) = self.view.as_mut() else {
            return Answer::Nothing;
        };
        let service = desk.live.service_ref();
        let Some((sender, path)) = service.mirror().reference(target) else {
            return say_focus_notice(desk, ReviewFocusNotice::Unavailable, cause);
        };
        let reference = ReferenceObject { sender, path };
        if !AuditOrigin::from_focus(service, reference).is_some_and(AuditOrigin::permits_caret) {
            return say_focus_notice(desk, ReviewFocusNotice::Unavailable, cause);
        }
        if matches!(plan, FocusPlan::Read) && reference != desk.focus() {
            return say_focus_notice(desk, ReviewFocusNotice::Unavailable, cause);
        }
        let call = match plan {
            FocusPlan::Read => ReviewFocusCall::ReadCaret,
            FocusPlan::Grab(_) => ReviewFocusCall::GrabFocus,
            FocusPlan::Set(offset) => ReviewFocusCall::SetCaret(offset),
        };
        let sender = sender.to_owned();
        let path = path.to_owned();
        let reference = ReferenceObject {
            sender: &sender,
            path: &path,
        };
        let mut request = RequestReviewFocus::default();
        if desk
            .live
            .service()
            .start_review_focus(&mut request, reference, call)
            .is_err()
        {
            return say_focus_notice(desk, ReviewFocusNotice::Unavailable, cause);
        }
        audit.focus_exchange = Some(Box::new(FocusExchange {
            request,
            target,
            plan,
            cause,
        }));
        Answer::Nothing
    }

    // Collects a finished reply and moves on to the next step.
    pub(super) fn advance_focus_exchange(&mut self, desk: &mut Desk) -> Answer {
        let Some(audit) = self.view.as_mut() else {
            return Answer::Nothing;
        };
        let Some(exchange) = audit.focus_exchange.as_mut() else {
            return Answer::Nothing;
        };
        let reply = desk
            .live
            .service()
            .advance_review_focus(&mut exchange.request);
        if matches!(reply, Ok(ReviewFocusReply::Pending)) {
            return Answer::Nothing;
        }
        let (target, plan, cause) = (exchange.target, exchange.plan, exchange.cause);
        let has_changed = audit.stale_item;
        audit.focus_exchange = None;
        match (plan, reply) {
            (FocusPlan::Read, Ok(ReviewFocusReply::Caret(offset))) => self.follow_caret(
                desk,
                ReviewPoint {
                    object: target,
                    offset,
                },
                cause,
            ),
            // the place is looked for again in the new text
            (FocusPlan::Grab(_), Ok(ReviewFocusReply::Adjusted)) if has_changed => {
                audit.response = Some(AuditResponse::FocusReviewed(cause));
                Answer::Nothing
            }
            // the focus itself changes the view, so the line is compared once it is read again
            (FocusPlan::Set(_), Ok(ReviewFocusReply::Adjusted)) if has_changed => {
                audit.response = Some(AuditResponse::FocusMoved(cause));
                Answer::Nothing
            }
            (FocusPlan::Grab(offset), Ok(ReviewFocusReply::Adjusted)) => {
                self.start_focus_exchange(desk, target, FocusPlan::Set(offset), cause)
            }
            (FocusPlan::Set(_), Ok(ReviewFocusReply::Adjusted)) => {
                say_focus_notice(desk, ReviewFocusNotice::Moved, cause)
            }
            _ => say_focus_notice(desk, ReviewFocusNotice::Unavailable, cause),
        }
    }

    // Places the review only if the reply still belongs to its view.
    fn follow_caret(&mut self, desk: &mut Desk, point: ReviewPoint, cause: u32) -> Answer {
        let Some(audit) = self.view.as_mut() else {
            return Answer::Nothing;
        };
        let target = audit.request.origin();
        if audit.stale_item
            || point.object != audit.request.anchor()
            || target.sender != desk.bus.as_str()
            || target.path != desk.path.as_str()
        {
            return desk.say(ReviewNotice::PartialView.text(desk.language), cause);
        }
        if !audit.cursor.locate_source(&audit.rows, point) {
            audit.rows.open_line_at(point);
        }
        if !audit.cursor.locate_source(&audit.rows, point) {
            return say_focus_notice(desk, ReviewFocusNotice::OutsideView, cause);
        }
        let notice = ReviewFocusNotice::Following.text(desk.language);
        Answer::Review(
            AuditResponse::ReadOut(cause, ReviewAction::READ_LINE),
            Some(notice),
        )
    }
}

// States the confirmation or the reason the point did not move.
fn say_focus_notice(desk: &mut Desk, notice: ReviewFocusNotice, cause: u32) -> Answer {
    desk.say(notice.text(desk.language), cause)
}
