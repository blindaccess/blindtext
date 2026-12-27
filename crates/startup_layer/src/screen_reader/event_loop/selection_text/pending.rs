//! A question about the selection that waits for its answer, or that is asked again.

use std::error::Error;
use std::time::{Duration, Instant};

use domain::{ChangeSelectionText, ObjectId};
use infrastructure_atspi::service::QuerySelectionText;

use super::super::ReaderLoop;
use super::SelectionText;

/// The wait before asking again for a range that came empty, doubled each time.
const FIRST_RETRY: Duration = Duration::from_millis(3);
const MAXIMUM_ATTEMPTS: u8 = 4;
/// The wait for a question that does not fit among those in flight.
const PAUSE_WITHOUT_ROOM: Duration = Duration::from_millis(20);

#[derive(Clone, Copy)]
pub(super) struct Pending {
    pub hour: Instant,
    pub change_event: Option<ChangeSelectionText>,
    pub document_value: Option<ObjectId>,
    /// Times that the application gave an empty range for a selection that it has.
    pub attempts: u8,
}

impl Pending {
    // The first question about the selection of the focus.
    pub(super) const fn in_focus(hour: Instant, attempts: u8) -> Self {
        Self {
            hour,
            change_event: None,
            document_value: None,
            attempts,
        }
    }

    // The question about the text of a selection that changed.
    pub(super) const fn with_change(hour: Instant, change_event: ChangeSelectionText) -> Self {
        Self {
            hour,
            change_event: Some(change_event),
            document_value: None,
            attempts: 0,
        }
    }
}

impl SelectionText {
    // A new question takes the place of the text of a change, so it has to find that change again.
    // It ends even if the application moves its cursor with every answer.
    pub(super) fn recall_unsaid(&mut self) {
        let is_first = self.recalled < MAXIMUM_ATTEMPTS;
        if let Some(before) = self.unsaid.take().filter(|_| is_first) {
            self.current_state = before;
            self.recalled += 1;
        }
    }

    // A movement of the cursor asks about the selection once the text on its way has been said.
    pub(super) fn asks_later(&mut self, hour: Instant) -> bool {
        let is_later = self.unsaid.is_some();
        if is_later {
            self.again = Some((hour, Pending::in_focus(hour, 0)));
        }
        is_later
    }

    // The last change was said, or there is none.
    pub(super) const fn settle_change(&mut self) {
        self.unsaid = None;
        self.recalled = 0;
    }

    // Thunderbird tells a new selection and answers `0 0` for its range during a millisecond.
    pub(super) fn ask_again(&mut self, failed: Pending, now: Instant) {
        if failed.change_event.is_none() && failed.attempts < MAXIMUM_ATTEMPTS {
            let next = Pending::in_focus(failed.hour, failed.attempts + 1);
            self.again = Some((now + FIRST_RETRY * (1 << failed.attempts), next));
        }
    }

    // Ask later a question that had no room. The application has not refused it.
    pub(super) fn ask_when_room(&mut self, pending: Pending) {
        let next = Pending::in_focus(pending.hour, pending.attempts);
        self.again = Some((Instant::now() + PAUSE_WITHOUT_ROOM, next));
    }

    // When the reader has to wake up to ask again. The answer on its way wakes it up before.
    pub(in super::super) fn deadline(&self) -> Option<Instant> {
        self.again
            .filter(|_| self.pending.is_none())
            .map(|(when, _)| when)
    }
}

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
        } else {
            selection.ask_again(pending, Instant::now());
        }
        self.say_selection_read(pending)
    }

    // Ask for the range of the only selection, now or when there is room.
    pub(super) fn request_first_range(&mut self, pending: Pending) {
        if !self.request_selection(QuerySelectionText::FirstRange, pending) {
            self.announcement.selection.ask_when_room(pending);
        }
    }

    // Ask again when it is time, if the focus is still the same.
    pub(super) fn repeat_selection_question(&mut self, now: Instant) {
        let due = self
            .announcement
            .selection
            .again
            .take_if(|(when, _)| *when <= now);
        if let Some((_, pending)) = due
            && self.selection_continues_current(pending)
            && !self.request_selection(QuerySelectionText::Quantity, pending)
        {
            self.announcement.selection.ask_when_room(pending);
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::super::Disambiguation;
    use super::*;

    // The cursor moves while the text of a new selection is on its way.
    #[test]
    fn a_change_that_nobody_said_is_found_again() {
        let mut selection = SelectionText::new_instance();
        let range = domain::RangeText::new_item(0, 5, 5).unwrap();
        let selected = Disambiguation::ValueRange(range);
        // Ask for the text of the selection, and for the selection again before the text comes.
        let ask_twice = |selection: &mut SelectionText| {
            selection.current_state = selected;
            selection.unsaid = Some(Disambiguation::NoSelection);
            selection.recall_unsaid();
            selection.current_state == Disambiguation::NoSelection
        };
        for _ in 0..MAXIMUM_ATTEMPTS {
            assert!(ask_twice(&mut selection));
        }
        assert!(!ask_twice(&mut selection));
        // once it is said, another question does not say it again
        selection.settle_change();
        selection.recall_unsaid();
        assert!(selection.current_state == selected);
        assert!(ask_twice(&mut selection));
    }

    // A cursor that moves meanwhile waits for the text, and does not keep the reader awake.
    #[test]
    fn a_cursor_waits_for_the_text_on_its_way() {
        let mut selection = SelectionText::new_instance();
        let now = Instant::now();
        assert!(!selection.asks_later(now));
        selection.unsaid = Some(Disambiguation::NoSelection);
        selection.pending = Some(Pending::in_focus(now, 0));
        assert!(selection.asks_later(now) && selection.unsaid.is_some());
        assert!(selection.deadline().is_none());
        selection.pending = None;
        assert_eq!(selection.deadline(), Some(now));
    }

    // An empty range is asked again a few times, and a failed text never is.
    #[test]
    fn an_empty_range_is_asked_again_a_few_times() {
        let mut selection = SelectionText::new_instance();
        let now = Instant::now();
        let mut waits = Vec::new();
        let mut pending = Pending::in_focus(now, 0);
        loop {
            selection.again = None;
            selection.ask_again(pending, now);
            let Some((when, next)) = selection.again else {
                break;
            };
            waits.push((when - now).as_millis());
            pending = next;
        }
        assert_eq!(waits, [3, 6, 12, 24]);
        let range = domain::RangeText::new_item(2, 5, 5).unwrap();
        pending = Pending::in_focus(now, 0);
        pending.change_event = Some(domain::ChangeSelectionText::entre(None, Some(range)));
        selection.ask_again(pending, now);
        assert!(selection.deadline().is_none());
    }
}
