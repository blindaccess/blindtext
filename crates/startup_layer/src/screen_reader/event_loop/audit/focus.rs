//! Synchronizes the two points through explicit review commands.

use std::error::Error;

use domain::{ObjectId, ReviewCursor, ReviewPoint};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::navigation_target::web_document;
use infrastructure_atspi::service::{RequestReviewFocus, ReviewFocusCall, ReviewFocusReply};
use messages::screen_reader::{ReviewFocusNotice, ReviewNotice};

use super::{AuditOrigin, AuditResponse, ReaderLoop, ReviewAction};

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

impl ReaderLoop {
    // Arms the review of the object that has focus and queries its cursor.
    pub(in super::super) fn align_review_with_focus(&mut self) -> Result<(), Box<dyn Error>> {
        let cause = self.audit_cause();
        let document = self
            .focus_current()
            .and_then(|focus| web_document(self.live.service_ref().mirror(), focus));
        let Some(audit) = self.commands.audit.as_mut().filter(|audit| {
            audit.origin_state == AuditOrigin::WebDocument && audit.web_document == document
        }) else {
            return self.open_audit(AuditResponse::FollowFocus(cause));
        };
        // The review of this page stays open and only moves its cursor.
        if audit.busy() {
            return self.say_review_notice(ReviewNotice::InProgress, cause);
        }
        if audit.stale_item {
            audit.response = Some(AuditResponse::FollowFocus(cause));
            return Ok(());
        }
        self.review_web_focus(cause)
    }

    // Tell once that the review is not where the last jump went. The next order starts from there.
    pub(super) fn take_misplaced(&mut self) -> bool {
        let audit = self.commands.audit.as_mut();
        audit.is_some_and(|audit| std::mem::take(&mut audit.misplaced))
    }

    // Copy what was heard, also if the page changed since then, while its origin is there.
    pub(in super::super) fn reviewed_text(&self) -> Option<&str> {
        let audit = self.commands.audit.as_ref()?;
        if audit.busy()
            || audit.awaits_target()
            || audit.misplaced
            || !audit.origin_is_current(self.live.service_ref())
        {
            return None;
        }
        audit
            .cursor
            .read(&audit.rows, audit.last_unit)
            .filter(|text| !text.trim().is_empty())
    }

    // Move the review of a page to the focused object and read its line.
    fn review_web_focus(&mut self, cause: u32) -> Result<(), Box<dyn Error>> {
        self.release_structural_position();
        let focus = self.focus_current();
        let Some((audit, focus)) = self.commands.audit.as_mut().zip(focus) else {
            return Ok(());
        };
        if audit.web_document == Some(focus) {
            audit.cursor = ReviewCursor::default();
        } else {
            audit.place_cursor(self.live.service_ref().mirror(), focus);
        }
        if audit.awaits_target() {
            return self.say_review_notice(ReviewNotice::InProgress, cause);
        }
        let notice = ReviewFocusNotice::AtFocus.text(self.voice.language());
        self.say_review(
            AuditResponse::ReadOut(cause, ReviewAction::READ_LINE),
            Some(notice),
        )
    }

    // Moves focus to the review point if the scroll is still current.
    pub(in super::super) fn focus_reviewed_text(&mut self) -> Result<(), Box<dyn Error>> {
        let cause = self.audit_cause();
        let Some(audit) = self.commands.audit.as_ref() else {
            return self.say_review_notice(ReviewNotice::Inactive, cause);
        };
        if audit.busy() || audit.awaits_target() {
            return self.say_review_notice(ReviewNotice::InProgress, cause);
        }
        let is_stale = audit.stale_item;
        if self.take_misplaced() {
            return self.say_review_notice(ReviewNotice::PlaceWithoutText, cause);
        }
        if is_stale {
            if let Some(audit) = self.commands.audit.as_mut() {
                audit.response = Some(AuditResponse::FocusReviewed(cause));
            }
            return Ok(());
        }
        self.focus_reviewed_position(cause)
    }

    // Requests the focus and the cursor from the object under the review point.
    pub(super) fn focus_reviewed_position(&mut self, cause: u32) -> Result<(), Box<dyn Error>> {
        let Some(audit) = self.commands.audit.as_ref() else {
            return self.say_review_notice(ReviewNotice::Inactive, cause);
        };
        // the new lines may not have the place yet, and another field may stand in its height
        if audit.awaits_target() {
            return self.say_review_notice(ReviewNotice::InProgress, cause);
        }
        let Some(point) = audit.cursor.source_position(&audit.rows) else {
            return self.say_focus_notice(ReviewFocusNotice::OutsideView, cause);
        };
        let Ok(offset) = i32::try_from(point.offset) else {
            return self.say_focus_notice(ReviewFocusNotice::OutsideView, cause);
        };
        let mirror = self.live.service_ref().mirror();
        let focused = mirror.id_de(self.bus.as_str(), self.file_path.as_str());
        let plan = if focused == Some(point.object) {
            FocusPlan::Set(offset)
        } else {
            FocusPlan::Grab(offset)
        };
        self.start_focus_exchange(point.object, plan, cause)
    }

    // Queries the cursor of the object that just opened the view.
    pub(super) fn review_focused_caret(&mut self, cause: u32) -> Result<(), Box<dyn Error>> {
        let Some(audit) = self.commands.audit.as_ref() else {
            return Ok(());
        };
        if audit.origin_state == AuditOrigin::WebDocument {
            return self.review_web_focus(cause);
        }
        self.start_focus_exchange(audit.request.anchor(), FocusPlan::Read, cause)
    }

    // Starts the exchange stage if the object still accepts review.
    fn start_focus_exchange(
        &mut self,
        target: ObjectId,
        plan: FocusPlan,
        cause: u32,
    ) -> Result<(), Box<dyn Error>> {
        let Some(audit) = self.commands.audit.as_mut() else {
            return Ok(());
        };
        let service = self.live.service_ref();
        let Some((sender, file_path)) = service.mirror().reference(target) else {
            return self.say_focus_notice(ReviewFocusNotice::Unavailable, cause);
        };
        let reference = ReferenceObject { sender, file_path };
        if !AuditOrigin::from_focus(service, reference).is_some_and(AuditOrigin::permits_caret) {
            return self.say_focus_notice(ReviewFocusNotice::Unavailable, cause);
        }
        if matches!(plan, FocusPlan::Read)
            && (sender != self.bus.as_str() || file_path != self.file_path.as_str())
        {
            return self.say_focus_notice(ReviewFocusNotice::Unavailable, cause);
        }
        let call = match plan {
            FocusPlan::Read => ReviewFocusCall::ReadCaret,
            FocusPlan::Grab(_) => ReviewFocusCall::GrabFocus,
            FocusPlan::Set(offset) => ReviewFocusCall::SetCaret(offset),
        };
        let sender = sender.to_owned();
        let file_path = file_path.to_owned();
        let reference = ReferenceObject {
            sender: &sender,
            file_path: &file_path,
        };
        let mut request = RequestReviewFocus::new_item();
        if self
            .live
            .service()
            .start_review_focus(&mut request, reference, call)
            .is_err()
        {
            return self.say_focus_notice(ReviewFocusNotice::Unavailable, cause);
        }
        audit.focus_exchange = Some(Box::new(FocusExchange {
            request,
            target,
            plan,
            cause,
        }));
        Ok(())
    }

    // Collects a finished reply and moves on to the next step.
    pub(super) fn advance_focus_exchange(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(audit) = self.commands.audit.as_mut() else {
            return Ok(());
        };
        let Some(exchange) = audit.focus_exchange.as_mut() else {
            return Ok(());
        };
        let reply = self
            .live
            .service()
            .advance_review_focus(&mut exchange.request);
        if matches!(reply, Ok(ReviewFocusReply::Pending)) {
            return Ok(());
        }
        let (target, plan, cause) = (exchange.target, exchange.plan, exchange.cause);
        let has_changed = audit.stale_item;
        audit.focus_exchange = None;
        match (plan, reply) {
            (FocusPlan::Read, Ok(ReviewFocusReply::Caret(offset))) => self.follow_caret(
                ReviewPoint {
                    object: target,
                    offset,
                },
                cause,
            ),
            // the place is looked for again in the new text
            (FocusPlan::Grab(_), Ok(ReviewFocusReply::Adjusted)) if has_changed => {
                audit.response = Some(AuditResponse::FocusReviewed(cause));
                Ok(())
            }
            (FocusPlan::Set(_), Ok(ReviewFocusReply::Adjusted)) if has_changed => {
                self.say_review_notice(ReviewNotice::PartialView, cause)
            }
            (FocusPlan::Grab(offset), Ok(ReviewFocusReply::Adjusted)) => {
                self.start_focus_exchange(target, FocusPlan::Set(offset), cause)
            }
            (FocusPlan::Set(_), Ok(ReviewFocusReply::Adjusted)) => {
                self.say_focus_notice(ReviewFocusNotice::Moved, cause)
            }
            _ => self.say_focus_notice(ReviewFocusNotice::Unavailable, cause),
        }
    }

    // Places the review only if the reply still belongs to its view.
    fn follow_caret(&mut self, point: ReviewPoint, cause: u32) -> Result<(), Box<dyn Error>> {
        let Some(audit) = self.commands.audit.as_mut() else {
            return Ok(());
        };
        let target = audit.request.origin();
        if audit.stale_item
            || point.object != audit.request.anchor()
            || target.sender != self.bus.as_str()
            || target.file_path != self.file_path.as_str()
        {
            return self.say_review_notice(ReviewNotice::PartialView, cause);
        }
        if !audit.cursor.locate_source(&audit.rows, point) {
            audit.rows.open_line_at(point);
        }
        if !audit.cursor.locate_source(&audit.rows, point) {
            return self.say_focus_notice(ReviewFocusNotice::OutsideView, cause);
        }
        let notice = ReviewFocusNotice::Following.text(self.voice.language());
        self.say_review(
            AuditResponse::ReadOut(cause, ReviewAction::READ_LINE),
            Some(notice),
        )
    }

    // States the confirmation or the reason the point did not move.
    fn say_focus_notice(
        &mut self,
        notice: ReviewFocusNotice,
        cause: u32,
    ) -> Result<(), Box<dyn Error>> {
        self.announce_audit_state(notice.text(self.voice.language()), cause)
    }
}
