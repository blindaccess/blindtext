//! What the loop does for the review: it takes its orders, gives it the events and says its answers.

use domain::ReaderCommand;
use messages::screen_reader::ReviewNotice;

use super::super::ReaderLoop;
use crate::LoopError;

impl ReaderLoop {
    // Sends the review orders to the active view and its actions.
    pub(in super::super) fn execute_review_command(
        &mut self,
        command: ReaderCommand,
    ) -> Option<Result<(), LoopError>> {
        use application_layer::session_bus::ClipboardEdit::{Append, Copy};
        use domain::ReaderCommand::{
            AppendItReviewedToTheClipboard, CopyItReviewed, SearchReviewClipboard,
        };
        match command {
            CopyItReviewed => return Some(self.copy_reviewed_text(Copy)),
            AppendItReviewedToTheClipboard => return Some(self.copy_reviewed_text(Append)),
            SearchReviewClipboard => return Some(self.start_review_search()),
            _ => {}
        }
        let focus = self.focus_current();
        let review = &mut self.commands.review;
        let answer = review.execute(&mut self.desk, focus, command)?;
        Some(self.give(answer))
    }

    // Queries the clipboard only when a new search is requested.
    pub(super) fn start_review_search(&mut self) -> Result<(), LoopError> {
        if self.commands.review.view.is_none() {
            let cause = self.desk.new_cause();
            let notice = ReviewNotice::Inactive.text(self.desk.language);
            let answer = self.desk.say(notice, cause);
            return self.give(answer);
        }
        self.request_review_query()
    }

    // Marks what changed in the open review.
    pub(in super::super) fn handle_audit_changes(&mut self) {
        self.commands.review.note_changes(&self.desk, &self.events);
    }

    // Goes on with the lines and the exchange with the focus that the review waits for.
    pub(in super::super) fn advance_review(&mut self) -> Result<(), LoopError> {
        let answer = self.commands.review.advance_focus_exchange(&mut self.desk);
        self.give(answer)?;
        self.advance_rest_of_unit()?;
        if self.commands.review.view.is_none() {
            return Ok(());
        }
        let focus = self.focus_current();
        let answer = self.commands.review.advance(&mut self.desk, focus);
        self.give(answer)
    }

    // Goes on with the jump that the user asked.
    pub(in super::super) fn advance_structure(&mut self) -> Result<(), LoopError> {
        if !self.commands.review.structure.is_busy() {
            return Ok(());
        }
        let focus = self.focus_current();
        let review = &mut self.commands.review;
        let answer = review.advance_structure(&mut self.desk, focus);
        self.give(answer)
    }

    // Looks for the elements of the page and its farther lines, once the focus has no questions.
    pub(in super::super) fn advance_review_background(&mut self) {
        let focus = self.focus_current();
        let is_free = self.details.pending.is_none();
        let review = &mut self.commands.review;
        review.advance_structural_background(&mut self.desk, focus, is_free);
        if is_free {
            review.advance_review_expansion(&mut self.desk);
        }
    }
}
