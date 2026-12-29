//! Asks again for a selection that did not come.

use std::error::Error;
use std::time::Instant;

use application_layer::selection_watch::{Pending, SelectionNotice};
use infrastructure_atspi::service::QuerySelectionText;

use super::super::ReaderLoop;

impl ReaderLoop {
    // Ask again for a selection that did not come, or say its change without the text.
    pub(super) fn failure_selection(&mut self, pending: Pending) -> Result<(), Box<dyn Error>> {
        let selection = &mut self.announcement.selection;
        selection.spoken_text.clear();
        self.live
            .service()
            .cancel_selection_text(&mut selection.request);
        if pending.document_value.is_some() {
            self.request_selection_in_focus(pending.hour);
        } else if selection.questions.fail(pending, Instant::now()) {
            return self.say_selection(pending.hour, SelectionNotice::Unread);
        }
        self.say_selection_read(pending)
    }

    // Ask for the only range. No other answer would come after a refusal.
    pub(super) fn request_first_range(&mut self, pending: Pending) -> Result<(), Box<dyn Error>> {
        if self.request_selection(QuerySelectionText::FirstRange, pending.of_range()) {
            return Ok(());
        }
        self.failure_selection(pending)
    }

    // Ask again when it is time, if the focus is still the same.
    pub(super) fn repeat_selection_question(&mut self, now: Instant) {
        let due = self.announcement.selection.questions.take_due(now);
        if let Some(pending) = due
            && self.selection_continues_current(pending)
        {
            let query = if pending.document_value.is_some() {
                QuerySelectionText::DocumentText
            } else {
                QuerySelectionText::Quantity
            };
            self.request_selection(query, pending);
        }
    }
}
