//! Finds the text copied in the active review view.

use domain::ReviewSearch;
use messages::screen_reader::{ReviewNotice, ReviewSearchNotice};

use super::super::desk::{Answer, Desk};
use super::{AuditResponse, Review, ReviewAction};

impl Review {
    // Keeps a valid term so it can be repeated in both directions.
    pub(in crate::event_loop) fn accept_review_query(
        &mut self,
        desk: &mut Desk,
        text: Option<&str>,
        cause: u32,
    ) -> Answer {
        let Some(audit) = self.view.as_mut() else {
            return Answer::Nothing;
        };
        let Some(text) = text
            .map(str::trim)
            .filter(|text| !text.is_empty() && !text.contains(['\r', '\n']))
        else {
            return say_review_search(desk, ReviewSearchNotice::NeedQuery, cause);
        };
        audit.search_query = Some(text.to_owned());
        self.schedule_review_search(desk, ReviewSearch::FromCurrent, cause)
    }

    // Repeats the search from the current review point.
    pub(super) fn search_review(&mut self, desk: &mut Desk, movement: ReviewSearch) -> Answer {
        let cause = desk.new_cause();
        self.schedule_review_search(desk, movement, cause)
    }

    // Waits for a current view before searching the text.
    fn schedule_review_search(
        &mut self,
        desk: &mut Desk,
        movement: ReviewSearch,
        cause: u32,
    ) -> Answer {
        let Some(audit) = self.view.as_mut() else {
            return desk.say(ReviewNotice::Inactive.text(desk.language), cause);
        };
        if audit.busy() || audit.awaits_target() {
            return desk.say(ReviewNotice::InProgress.text(desk.language), cause);
        }
        if audit.stale_item {
            audit.response = Some(AuditResponse::Search(cause, movement));
            return Answer::Nothing;
        }
        self.find_in_review(desk, movement, cause)
    }

    // Announces the found row and leaves the point on its match.
    pub(super) fn find_in_review(
        &mut self,
        desk: &mut Desk,
        movement: ReviewSearch,
        cause: u32,
    ) -> Answer {
        let Some(audit) = self.view.as_mut() else {
            return Answer::Nothing;
        };
        let Some(query) = audit.search_query.as_deref() else {
            return say_review_search(desk, ReviewSearchNotice::NeedQuery, cause);
        };
        if !audit.cursor.find(&audit.rows, query, movement) {
            // the lines that are on their way may have it
            if audit.expanding() {
                return desk.say(ReviewNotice::InProgress.text(desk.language), cause);
            }
            return say_review_search(desk, ReviewSearchNotice::NoMatch, cause);
        }
        audit.forget_destinations();
        self.release_structural_position(desk);
        let notice = ReviewSearchNotice::Match.text(desk.language);
        Answer::Review(
            AuditResponse::ReadOut(cause, ReviewAction::READ_LINE),
            Some(notice),
        )
    }
}

// Presents the result in the session language.
fn say_review_search(desk: &mut Desk, notice: ReviewSearchNotice, cause: u32) -> Answer {
    desk.say(notice.text(desk.language), cause)
}
