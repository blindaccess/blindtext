//! Finds the text copied in the active review view.

use std::error::Error;

use domain::ReviewSearch;
use messages::screen_reader::{ReviewNotice, ReviewSearchNotice};

use super::{AuditResponse, ReaderLoop, ReviewAction};

impl ReaderLoop {
    // Queries the clipboard only when a new search is requested.
    pub(super) fn start_review_search(&mut self) -> Result<(), Box<dyn Error>> {
        if self.commands.audit.is_none() {
            let cause = self.audit_cause();
            return self.say_review_notice(ReviewNotice::Inactive, cause);
        }
        self.request_review_query()
    }

    // Keeps a valid term so it can be repeated in both directions.
    pub(in crate::screen_reader::event_loop) fn accept_review_query(
        &mut self,
        text: Option<&str>,
        cause: u32,
    ) -> Result<(), Box<dyn Error>> {
        let Some(audit) = self.commands.audit.as_mut() else {
            return Ok(());
        };
        let Some(text) = text
            .map(str::trim)
            .filter(|text| !text.is_empty() && !text.contains(['\r', '\n']))
        else {
            return self.say_review_search(ReviewSearchNotice::NeedQuery, cause);
        };
        audit.search_query = Some(text.to_owned());
        self.schedule_review_search(ReviewSearch::FromCurrent, cause)
    }

    // Repeats the search from the current review point.
    pub(super) fn search_review(&mut self, movement: ReviewSearch) -> Result<(), Box<dyn Error>> {
        let cause = self.audit_cause();
        self.schedule_review_search(movement, cause)
    }

    // Waits for a current view before searching the text.
    fn schedule_review_search(
        &mut self,
        movement: ReviewSearch,
        cause: u32,
    ) -> Result<(), Box<dyn Error>> {
        let Some(audit) = self.commands.audit.as_mut() else {
            return self.say_review_notice(ReviewNotice::Inactive, cause);
        };
        if audit.busy() || audit.awaits_target() {
            return self.say_review_notice(ReviewNotice::InProgress, cause);
        }
        if audit.stale_item {
            audit.response = Some(AuditResponse::Search(cause, movement));
            return Ok(());
        }
        self.find_in_review(movement, cause)
    }

    // Announces the found row and leaves the point on its match.
    pub(super) fn find_in_review(
        &mut self,
        movement: ReviewSearch,
        cause: u32,
    ) -> Result<(), Box<dyn Error>> {
        let Some(audit) = self.commands.audit.as_mut() else {
            return Ok(());
        };
        let Some(query) = audit.search_query.as_deref() else {
            return self.say_review_search(ReviewSearchNotice::NeedQuery, cause);
        };
        if !audit.cursor.find(&audit.rows, query, movement) {
            // the lines that are on their way may have it
            if audit.expanding() {
                return self.say_review_notice(ReviewNotice::InProgress, cause);
            }
            return self.say_review_search(ReviewSearchNotice::NoMatch, cause);
        }
        self.release_structural_position();
        let notice = ReviewSearchNotice::Match.text(self.voice.language());
        self.say_review(
            AuditResponse::ReadOut(cause, ReviewAction::READ_LINE),
            Some(notice),
        )
    }

    // Presents the result in the session language.
    fn say_review_search(
        &mut self,
        notice: ReviewSearchNotice,
        cause: u32,
    ) -> Result<(), Box<dyn Error>> {
        self.announce_audit_state(notice.text(self.voice.language()), cause)
    }
}
