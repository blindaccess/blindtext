//! What follows when the lines of the review are ready.

use application_layer::queries::StateReview;
use domain::{ObjectId, ReviewUnit};

use super::super::desk::{Answer, Desk};
use super::{AuditResponse, Review, ReviewFlat, announce_missing_review};

impl Review {
    // Put the new lines under the cursor and answer the order that waited for them.
    pub(super) fn publish_review(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        response: AuditResponse,
        status: StateReview,
    ) -> Answer {
        let Some(audit) = self.view.as_mut() else {
            return Answer::Nothing;
        };
        audit.response = None;
        let line = |audit: &ReviewFlat| {
            let line = audit.cursor.read(&audit.rows, ReviewUnit::Line);
            line.map(str::to_owned)
        };
        let before = line(audit);
        let is_in_place = audit.update_rows(self.positions.restore_for(
            audit,
            response,
            desk.live.service_ref().mirror(),
        ));
        if audit.rows.get(0).is_none() {
            return self.give_up_review(desk, response);
        }
        audit.expand_partial(status);
        if let AuditResponse::FocusMoved(cause) = response {
            let is_same_line = is_in_place && line(audit) == before;
            return Self::tell_moved_focus(desk, is_same_line, cause);
        }
        if let AuditResponse::FocusReviewed(cause) = response
            && !is_in_place
        {
            return self.refuse_lost_place(desk, cause);
        }
        self.finish_review(desk, focus, response, status)
    }

    // Leave a view without a line. A page that is still loading is asked again.
    fn give_up_review(&mut self, desk: &mut Desk, response: AuditResponse) -> Answer {
        self.discard_audit(desk);
        if matches!(response, AuditResponse::Prime(_)) {
            self.web.schedule_retry();
        }
        announce_missing_review(desk, response)
    }

    // The link with the focus queries the position when the view is ready.
    fn finish_review(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        response: AuditResponse,
        status: StateReview,
    ) -> Answer {
        match response {
            AuditResponse::Prime(_)
            | AuditResponse::FollowFragment(_)
            | AuditResponse::FocusMoved(_) => Answer::Nothing,
            AuditResponse::FollowFocus(cause) => self.review_focused_caret(desk, focus, cause),
            AuditResponse::FocusReviewed(cause) => self.focus_reviewed_position(desk, cause),
            AuditResponse::Search(cause, movement) => self.find_in_review(desk, movement, cause),
            _ => {
                let notice = response.notice(status);
                let language = desk.language;
                Answer::Review(response, notice.map(|notice| notice.text(language)))
            }
        }
    }
}
