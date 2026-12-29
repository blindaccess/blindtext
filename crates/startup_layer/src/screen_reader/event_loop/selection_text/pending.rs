//! A question about the selection that waits for its answer, or that is asked again.

use std::error::Error;
use std::time::{Duration, Instant};

use domain::{ChangeSelectionText, ObjectId};
use infrastructure_atspi::service::{QuerySelectionText, SelectionStartError};

use super::super::ReaderLoop;
use super::{Notice, SelectionText};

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
    /// Times that the application answered without the change that it had told.
    pub attempts: u8,
    /// The application said that something is selected, although its range has not come.
    pub is_selected: bool,
}

impl Pending {
    // The first question about the selection of the focus.
    pub(super) const fn in_focus(hour: Instant, attempts: u8) -> Self {
        Self {
            hour,
            change_event: None,
            document_value: None,
            attempts,
            is_selected: false,
        }
    }

    // The question about the range of a selection that is known to be there.
    pub(super) const fn of_range(self) -> Self {
        Self {
            is_selected: true,
            ..self
        }
    }

    // The question about the text of a selection that changed.
    pub(super) const fn with_change(self, change_event: ChangeSelectionText) -> Self {
        Self {
            change_event: Some(change_event),
            document_value: None,
            ..self
        }
    }
}

impl SelectionText {
    // A new question takes the place of the text of a change, so it has to find that change again.
    // It ends even if the application moves its cursor with every answer: what was selected before is
    // kept, and the change is said without its text.
    pub(super) fn recall_unsaid(&mut self) {
        if self.recalled < MAXIMUM_ATTEMPTS
            && let Some(before) = self.unsaid.take()
        {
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
            let next = Pending {
                is_selected: failed.is_selected,
                ..Pending::in_focus(failed.hour, failed.attempts + 1)
            };
            self.again = Some((now + FIRST_RETRY * (1 << failed.attempts), next));
        }
    }

    // Tell whether a selection that the user made will not be read, because nothing asks it again.
    fn is_left_unread(&self, failed: Pending) -> bool {
        self.is_told && failed.is_selected && failed.change_event.is_none() && self.again.is_none()
    }

    // The answer is the same as before. If a change was told, the application is not ready yet:
    // Thunderbird still answers for a moment as if nothing was selected.
    pub(super) fn note_unchanged(&mut self, answered: Pending, now: Instant) {
        if self.is_told {
            self.ask_again(Pending::in_focus(answered.hour, answered.attempts), now);
            self.is_told = self.again.is_some();
        }
    }

    // Keep the question that was sent. One that had no room is asked later, because the application
    // has not refused it and no other event would ask it again. Tells whether an answer will come.
    pub(super) fn follow_question(
        &mut self,
        pending: Pending,
        refusal: Option<&SelectionStartError>,
    ) -> bool {
        self.pending = refusal.is_none().then_some(pending);
        // the text of a change is not asked again: the change is said without it
        let waits =
            pending.change_event.is_none() && refusal.is_some_and(SelectionStartError::lacks_room);
        self.again = waits.then(|| (Instant::now() + PAUSE_WITHOUT_ROOM, pending));
        self.pending.is_some() || waits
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
            if selection.is_left_unread(pending) {
                return self.say_selection(pending.hour, Notice::Unread);
            }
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
        let due = self
            .announcement
            .selection
            .again
            .take_if(|(when, _)| *when <= now);
        if let Some((_, pending)) = due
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

#[cfg(test)]
mod test_suite {
    use infrastructure_atspi::service::ErrorService;
    use infrastructure_atspi::session::ErrorSession;
    use infrastructure_dbus::EndRequest;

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
        assert!(selection.unsaid == Some(Disambiguation::NoSelection));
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

    // The first question has no other event to bring it back if it does not fit.
    #[test]
    fn a_question_without_room_is_asked_once_there_is() {
        let room = ErrorSession::WithoutResponse(EndRequest::Denied);
        let room = SelectionStartError::Service(ErrorService::Session(room));
        let now = Instant::now();
        let first = Pending::in_focus(now, 0);
        let in_document = Pending {
            document_value: ObjectId::new_item(7),
            ..first
        };
        for question in [first, in_document] {
            let mut selection = SelectionText::new_instance();
            assert!(selection.follow_question(question, Some(&room)));
            assert!(selection.deadline().is_some_and(|when| when > now));
            let (_, next) = selection.again.unwrap();
            assert_eq!(next.document_value, question.document_value);
            assert!(selection.follow_question(next, None));
            assert!(selection.pending.is_some() && selection.deadline().is_none());
        }
        // an application that refuses, or the text of a change, has no second time
        let mut selection = SelectionText::new_instance();
        assert!(!selection.follow_question(first, Some(&ErrorService::Omitted.into())));
        let change = first.with_change(ChangeSelectionText::default());
        assert!(!selection.follow_question(change, Some(&room)));
        assert!(selection.deadline().is_none());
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
        pending = Pending::in_focus(now, 0)
            .with_change(domain::ChangeSelectionText::entre(None, Some(range)));
        selection.ask_again(pending, now);
        assert!(selection.deadline().is_none());
    }

    // A selection that is there and whose range never comes is told once, and not left in silence.
    #[test]
    fn a_selection_without_a_range_is_told_in_the_end() {
        let now = Instant::now();
        for (is_told, is_selected) in [(true, true), (true, false), (false, true)] {
            let mut selection = SelectionText::new_instance();
            selection.is_told = is_told;
            let mut pending = Pending::in_focus(now, 0);
            pending.is_selected = is_selected;
            for _ in 0..MAXIMUM_ATTEMPTS {
                selection.ask_again(pending, now);
                assert!(!selection.is_left_unread(pending));
                pending = selection.again.take().unwrap().1;
            }
            selection.ask_again(pending, now);
            let is_left = is_told && is_selected;
            assert_eq!(selection.is_left_unread(pending), is_left);
        }
    }

    // The question is repeated only after a change that was told, and not for ever.
    #[test]
    fn an_answer_without_the_told_change_is_asked_again() {
        let mut selection = SelectionText::new_instance();
        let now = Instant::now();
        let mut answered = Pending::in_focus(now, 0);
        selection.note_unchanged(answered, now);
        assert!(selection.deadline().is_none());
        selection.is_told = true;
        for _ in 0..MAXIMUM_ATTEMPTS {
            selection.note_unchanged(answered, now);
            answered = selection.again.take().unwrap().1;
        }
        selection.note_unchanged(answered, now);
        assert!(selection.deadline().is_none() && !selection.is_told);
    }
}
