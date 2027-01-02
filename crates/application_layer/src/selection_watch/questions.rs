//! A question about the selection that waits for its answer, or that is asked again.

use std::time::{Duration, Instant};

use domain::{ChangeSelectionText, ObjectId};

use super::MAXIMUM_ATTEMPTS;

/// The wait before asking again for a range that came empty, doubled each time.
const FIRST_RETRY: Duration = Duration::from_millis(3);
/// The wait for a question that does not fit among those in flight.
const PAUSE_WITHOUT_ROOM: Duration = Duration::from_millis(20);

/// How long a question waits for room before it counts as one without an answer.
const LONGEST_WITHOUT_ROOM: Duration = Duration::from_secs(1);
/// Times that an application that told a change may still answer as before, some 400 ms in all.
const MAXIMUM_UNCHANGED: u8 = 7;

/// What a question is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pending {
    pub hour: Instant,
    pub change_event: Option<ChangeSelectionText>,
    pub document_value: Option<ObjectId>,
    /// Times that the application answered without the change that it had told.
    attempts: u8,
    /// The application said that something is selected, although its range has not come.
    is_selected: bool,
    /// When it first had no room.
    without_room: Option<Instant>,
}

impl Pending {
    /// The first question about the selection of the focus.
    #[must_use]
    pub const fn in_focus(hour: Instant) -> Self {
        Self {
            hour,
            change_event: None,
            document_value: None,
            attempts: 0,
            is_selected: false,
            without_room: None,
        }
    }

    /// The question about the selections of a document around the focus.
    #[must_use]
    pub const fn in_document(hour: Instant, document: ObjectId) -> Self {
        Self {
            document_value: Some(document),
            ..Self::in_focus(hour)
        }
    }

    /// The question about the range of a selection that is known to be there.
    #[must_use]
    pub const fn of_range(self) -> Self {
        Self {
            is_selected: true,
            ..self
        }
    }

    /// The question about the text of a selection that changed.
    #[must_use]
    pub const fn with_change(self, change_event: ChangeSelectionText) -> Self {
        Self {
            change_event: Some(change_event),
            document_value: None,
            ..self
        }
    }
}

/// What became of a question on its way out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sending {
    Sent,
    /// Too many others wait for their answer.
    WithoutRoom,
    Refused,
}

/// The question in flight and the one that has to be asked later.
#[derive(Default)]
pub struct SelectionQuestions {
    pending: Option<Pending>,
    /// When to ask again after an answer without the change.
    again: Option<(Instant, Pending)>,
    /// The application told a change that no answer has shown yet.
    pub is_told: bool,
}

impl SelectionQuestions {
    /// The question in flight.
    #[must_use]
    pub const fn pending(&self) -> Option<Pending> {
        self.pending
    }

    /// The answer came.
    pub const fn close(&mut self) {
        self.pending = None;
    }

    /// Leaves every question.
    pub const fn leave(&mut self) {
        self.pending = None;
        self.again = None;
    }

    /// Tells whether an answer is on its way or will be asked again.
    #[must_use]
    pub const fn is_open(&self) -> bool {
        self.pending.is_some() || self.again.is_some()
    }

    /// Follows a question. One that had no room is asked later, because the application has not refused it
    /// and no other event would ask it again. Tells whether an answer will come.
    pub fn follow(&mut self, pending: Pending, sending: Sending, now: Instant) -> bool {
        let is_sent = sending == Sending::Sent;
        self.pending = is_sent.then_some(pending);
        // the text of a change is not asked again: the change is said without it
        let since = pending.without_room.unwrap_or(now);
        let waits = pending.change_event.is_none()
            && sending == Sending::WithoutRoom
            && now.saturating_duration_since(since) < LONGEST_WITHOUT_ROOM;
        let later = Pending {
            without_room: Some(since),
            ..pending
        };
        self.again = waits.then_some((now + PAUSE_WITHOUT_ROOM, later));
        is_sent || waits
    }

    /// Asks about the focus once the text on its way has been said.
    pub const fn ask_later(&mut self, hour: Instant) {
        self.again = Some((hour, Pending::in_focus(hour)));
    }

    /// Asks again after a failure. Tells whether a change that the application told will not be read,
    /// because nothing asks it any more.
    pub fn fail(&mut self, failed: Pending, now: Instant) -> bool {
        self.ask_again(failed, now, MAXIMUM_ATTEMPTS);
        self.is_told && failed.change_event.is_none() && self.again.is_none()
    }

    // Thunderbird tells a new selection and answers `0 0` for its range during a millisecond.
    fn ask_again(&mut self, failed: Pending, now: Instant, most: u8) {
        if failed.change_event.is_none() && failed.attempts < most {
            let next = Pending {
                attempts: failed.attempts + 1,
                ..failed
            };
            self.again = Some((now + FIRST_RETRY * (1 << failed.attempts), next));
        }
    }

    /// The answer is the same as before. If a change was told, the application is not ready yet:
    /// Thunderbird still answers for a moment as if nothing was selected.
    pub fn note_unchanged(&mut self, answered: Pending, now: Instant) {
        if self.is_told {
            let question = Pending {
                attempts: answered.attempts,
                ..Pending::in_focus(answered.hour)
            };
            self.ask_again(question, now, MAXIMUM_UNCHANGED);
            self.is_told = self.again.is_some();
        }
    }

    /// Takes the question whose time has come.
    pub fn take_due(&mut self, now: Instant) -> Option<Pending> {
        let due = self.again.take_if(|(when, _)| *when <= now);
        due.map(|(_, pending)| pending)
    }

    /// When the reader has to wake up to ask again. The answer on its way wakes it up before.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.again
            .filter(|_| self.pending.is_none())
            .map(|(when, _)| when)
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // A cursor that moves meanwhile waits for the text, and does not keep the reader awake.
    #[test]
    fn a_question_for_later_does_not_wake_up_the_reader() {
        let mut questions = SelectionQuestions::default();
        let now = Instant::now();
        assert!(questions.follow(Pending::in_focus(now), Sending::Sent, now));
        questions.ask_later(now);
        assert!(questions.deadline().is_none() && questions.is_open());
        questions.close();
        assert_eq!(questions.deadline(), Some(now));
    }

    // The first question has no other event to bring it back if it does not fit.
    #[test]
    fn a_question_without_room_is_asked_once_there_is() {
        let now = Instant::now();
        let later = now + PAUSE_WITHOUT_ROOM;
        let first = Pending::in_focus(now);
        let document = ObjectId::new(7).unwrap();
        for question in [first, Pending::in_document(now, document)] {
            let mut questions = SelectionQuestions::default();
            assert!(questions.follow(question, Sending::WithoutRoom, now));
            assert!(questions.take_due(now).is_none());
            assert_eq!(questions.deadline(), Some(later));
            let next = questions.take_due(later).unwrap();
            assert_eq!(next.document_value, question.document_value);
            assert!(questions.follow(next, Sending::Sent, later));
            assert!(questions.pending().is_some() && questions.deadline().is_none());
        }
        // an application that refuses, or the text of a change, has no second time
        let mut questions = SelectionQuestions::default();
        assert!(!questions.follow(first, Sending::Refused, now));
        let change = first.with_change(ChangeSelectionText::default());
        assert!(!questions.follow(change, Sending::WithoutRoom, now));
        assert!(!questions.is_open());
    }

    // A connection that stays full ends the wait, and one that has room in time does not.
    #[test]
    fn a_question_does_not_wait_for_room_for_ever() {
        let start = Instant::now();
        let document = ObjectId::new(7).unwrap();
        for first in [
            Pending::in_focus(start),
            Pending::in_document(start, document),
        ] {
            let mut questions = SelectionQuestions {
                is_told: true,
                ..SelectionQuestions::default()
            };
            let (mut now, mut question, mut notices) = (start, first, 0);
            loop {
                if !questions.follow(question, Sending::WithoutRoom, now) {
                    notices += u32::from(questions.fail(question, now));
                }
                let Some((when, next)) = questions.again else {
                    break;
                };
                assert_eq!(next.document_value, first.document_value);
                now = when;
                question = questions.take_due(now).unwrap();
            }
            assert_eq!(notices, 1);
            assert!((1000..1100).contains(&(now - start).as_millis()));
        }
    }

    // An empty range is asked again a few times, and a failed text never is.
    #[test]
    fn an_empty_range_is_asked_again_a_few_times() {
        let mut questions = SelectionQuestions::default();
        let now = Instant::now();
        let mut waits = Vec::new();
        let mut pending = Pending::in_focus(now);
        loop {
            questions.fail(pending, now);
            let Some((when, next)) = questions.again.take() else {
                break;
            };
            waits.push((when - now).as_millis());
            pending = next;
        }
        assert_eq!(waits, [3, 6, 12, 24]);
        let change = Pending::in_focus(now).with_change(ChangeSelectionText::default());
        questions.fail(change, now);
        assert!(questions.deadline().is_none());
    }

    // A change that never comes is told once, whether or not something is known to be selected. A look
    // that nobody asked for stays in silence.
    #[test]
    fn a_change_that_never_comes_is_told_in_the_end() {
        let now = Instant::now();
        for (is_told, is_selected) in [(true, true), (true, false), (false, true)] {
            let mut questions = SelectionQuestions {
                is_told,
                ..SelectionQuestions::default()
            };
            let mut pending = Pending::in_focus(now);
            pending.is_selected = is_selected;
            for _ in 0..MAXIMUM_ATTEMPTS {
                assert!(!questions.fail(pending, now));
                pending = questions.again.take().unwrap().1;
            }
            assert_eq!(questions.fail(pending, now), is_told);
        }
    }

    // The question is repeated only after a change that was told, and not for ever.
    #[test]
    fn an_answer_without_the_told_change_is_asked_again() {
        let mut questions = SelectionQuestions::default();
        let now = Instant::now();
        let mut answered = Pending::in_focus(now);
        questions.note_unchanged(answered, now);
        assert!(questions.deadline().is_none());
        questions.is_told = true;
        // the last time is well after the tenth of a second that a slow application takes
        let mut elapsed = Duration::ZERO;
        for _ in 0..MAXIMUM_UNCHANGED {
            questions.note_unchanged(answered, now);
            let (when, next) = questions.again.take().unwrap();
            elapsed += when - now;
            answered = next;
        }
        assert!(elapsed > Duration::from_millis(300));
        questions.note_unchanged(answered, now);
        assert!(questions.deadline().is_none() && !questions.is_told);
    }
}
