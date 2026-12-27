//! The selection that the reader already knows, or that came before its focus.

use std::time::{Duration, Instant};

use domain::ObjectId;

use super::super::ReaderLoop;
use super::{Disambiguation, SelectionText};

/// How long after its selection the cursor can come. They usually take a tenth of a millisecond.
const LATE_CURSOR: Duration = Duration::from_millis(50);

impl SelectionText {
    // The range that was selected in this object the last time that it was asked.
    pub(in super::super) fn known_range(&self, object: ObjectId) -> Option<domain::RangeText> {
        self.current_state
            .range_extent()
            .filter(|_| self.accessible_object == Some(object))
    }

    // Tell whether the cursor moved after the last question, in a batch without a new selection.
    fn is_doubtful(
        &mut self,
        selected: Option<Instant>,
        moved: Option<Instant>,
        focus: Option<ObjectId>,
    ) -> bool {
        let Some(moved) = moved else {
            self.before_cursor = selected.or(self.before_cursor);
            return false;
        };
        let before = self.before_cursor.take();
        let is_late =
            before.is_some_and(|hour| moved.saturating_duration_since(hour) < LATE_CURSOR);
        selected.is_none() && (is_late || self.is_known(focus))
    }

    // Tell whether the focus had a selection the last time that it was asked.
    fn is_known(&self, focus: Option<ObjectId>) -> bool {
        focus.is_some_and(|focus| self.known_range(focus).is_some())
    }
}

impl ReaderLoop {
    // Ask again when a movement of the cursor may have changed the answer about the selection.
    //
    // Firefox does not always tell that a selection is gone, and the next one would be compared
    // with it. It also tells a new one before the cursor, and answers as before until both came.
    pub(in super::super) fn check_known_selection(&mut self) {
        let focus = self.focus_current();
        let selection = &mut self.announcement.selection;
        let selected = selection.in_batch.take();
        let awaits_cursor = selection.before_cursor.is_some() || selection.is_known(focus);
        if selected.is_none() && !awaits_cursor {
            return;
        }
        let moved = self
            .verification_batch
            .displayable_with_time()
            .filter(|(event, _, _)| {
                (event.class_kind, event.value_type) == ("Object", "TextCaretMoved")
                    && event.accessible_object.sender == self.bus.as_str()
            })
            .map(|(_, _, hour)| hour)
            .last();
        if selection.is_doubtful(selected, moved, focus)
            && let Some(hour) = moved
            && !selection.asks_later(hour)
        {
            self.request_selection_in_focus(hour);
        }
    }

    // Ask for the selection that came before the focus was known.
    pub(in super::super) fn ask_early_selection(&mut self) {
        if let Some(hour) = self.announcement.selection.early.take() {
            self.request_selection_in_focus(hour);
        }
    }

    // A pending range change already describes this movement.
    pub(in super::super) fn changing_selection_in_focus(&self) -> bool {
        let selection = &self.announcement.selection;
        (selection.pending.is_some() || selection.again.is_some())
            && selection.current_state != Disambiguation::NoSelection
            && selection.accessible_object.is_some()
            && self.focus_current() == selection.accessible_object
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // The answer to a selection is only certain once its cursor has moved too.
    #[test]
    fn a_cursor_that_comes_after_its_selection_raises_the_question_again() {
        let mut selection = SelectionText::new_instance();
        let start = Instant::now();
        let after = |micros| Some(start + Duration::from_micros(micros));
        assert!(!selection.is_doubtful(after(0), after(10), None));
        assert!(!selection.is_doubtful(after(1_000), None, None));
        assert!(selection.is_doubtful(None, after(1_150), None));
        assert!(!selection.is_doubtful(None, after(1_200), None));
        // A key pressed much later is another movement.
        assert!(!selection.is_doubtful(after(2_000), None, None));
        assert!(!selection.is_doubtful(None, after(90_000), None));
        // With a known selection every movement may have ended it.
        let object = ObjectId::new_item(3);
        selection.accessible_object = object;
        let range = domain::RangeText::new_item(2, 5, 5).unwrap();
        selection.current_state = Disambiguation::ValueRange(range);
        assert!(selection.is_doubtful(None, after(95_000), object));
        assert!(!selection.is_doubtful(after(96_000), after(96_000), object));
        assert!(!selection.is_doubtful(None, after(97_000), ObjectId::new_item(4)));
    }
}
