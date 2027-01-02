//! Asks again for a selection that did not come.

use crate::LoopError;
use std::time::Instant;

use application_layer::{
    queries::{QuerySelectionText, SelectionQueries},
    selection_watch::{Pending, SelectionNotice},
};

use super::super::ReaderLoop;

impl ReaderLoop {
    // Ask again for a selection that did not come, or say its change without the text.
    pub(super) fn failure_selection(&mut self, pending: Pending) -> Result<(), LoopError> {
        let selection = &mut self.announcement.selection;
        selection.text.clear();
        self.desk
            .live
            .service()
            .cancel_selection_text(&mut selection.request);
        // the focus may be a button of the page, which has nothing selected of its own
        let is_asked =
            pending.document_value.is_some() && self.request_selection_in_focus(pending.hour);
        let questions = &mut self.announcement.selection.questions;
        if !is_asked && questions.fail(pending, Instant::now()) {
            return self.say_selection(pending.hour, SelectionNotice::Unread);
        }
        self.say_selection_read(pending)
    }

    // Ask for the only range. No other answer would come after a refusal.
    pub(super) fn request_first_range(&mut self, pending: Pending) -> Result<(), LoopError> {
        let pending = pending.of_range();
        if self.request_selection(QuerySelectionText::FirstRange, pending) {
            return Ok(());
        }
        self.failure_selection(pending)
    }

    // Ask again when it is time, if the focus is still the same.
    pub(super) fn repeat_selection_question(&mut self, now: Instant) -> Result<(), LoopError> {
        let due = self.announcement.selection.questions.take_due(now);
        if let Some(pending) = due
            && self.selection_continues_current(pending)
        {
            let query = if pending.document_value.is_some() {
                QuerySelectionText::DocumentText
            } else {
                QuerySelectionText::Quantity
            };
            if !self.request_selection(query, pending) {
                return self.failure_selection(pending);
            }
        }
        Ok(())
    }
}
