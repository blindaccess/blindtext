//! Whether to ask again what the focused object is, and what the user still has to hear of it.
//!
//! An application may be busy, may not know its own object yet, or may lose the events that told it. This
//! piece only decides when to ask: the question, its answer and the time are of the caller.

use std::time::{Duration, Instant};

const RETRY_DELAY: Duration = Duration::from_millis(250);
/// Each question waits for seconds, so this insists for about two minutes.
const MAXIMUM_RETRIES: u8 = 24;
/// An application that answers at once that it cannot say what has the focus is asked for a second.
const MAXIMUM_REFUSALS: u8 = 4;

/// A question in flight is not the same as one that waits for a busy application.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Idle,
    Waiting(Instant),
    Asking,
}

/// What to do now about the question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestionTurn {
    Nothing,
    Send,
    Collect,
}

/// What became of the question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusReply {
    InProgress,
    TimedOut,
    /// The answer came, or there will be none.
    Ended,
}

/// Whether the focus was said without what its page tells of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum MissingAttributes {
    #[default]
    No,
    /// They had not come, and this was the last key.
    Since(Option<u32>),
}

/// The question about the object that has the focus, while there is one.
#[derive(Debug, Default)]
pub struct FocusQuestions {
    state: State,
    attempts: u8,
    is_unannounced: bool,
    /// The object still has the focus, and only its data was lost.
    is_after_loss: bool,
    attributes: MissingAttributes,
}

impl FocusQuestions {
    /// Tells what to do now.
    #[must_use]
    pub fn turn(&self, now: Instant) -> QuestionTurn {
        match self.state {
            State::Idle => QuestionTurn::Nothing,
            State::Waiting(time) if now < time => QuestionTurn::Nothing,
            State::Waiting(_) => QuestionTurn::Send,
            State::Asking => QuestionTurn::Collect,
        }
    }

    /// Follows the question that was sent, and tells whether it has just ended. `is_unknown` tells if nothing
    /// can be said of the object yet.
    pub fn follow(&mut self, reply: FocusReply, is_unknown: bool, now: Instant) -> bool {
        match reply {
            FocusReply::InProgress => {
                self.state = State::Asking;
                return false;
            }
            FocusReply::TimedOut => self.retry(now + RETRY_DELAY, MAXIMUM_RETRIES),
            FocusReply::Ended => {
                self.state = State::Idle;
                if self.is_unannounced && is_unknown {
                    self.retry(now + RETRY_DELAY, MAXIMUM_REFUSALS);
                }
            }
        }
        true
    }

    /// The lost events may include the ones of the focus, so it is asked again from the beginning. One that
    /// nobody has said yet has to be said when the answer comes. The caller leaves the question from before.
    pub const fn note_loss(&mut self, now: Instant) {
        self.state = State::Waiting(now);
        self.attempts = 0;
        self.is_after_loss = true;
        self.attributes = MissingAttributes::No;
    }

    /// Notes that the focus was said without its attributes, after this key.
    pub const fn note_missing_attributes(&mut self, last_key: Option<u32>) {
        self.attributes = MissingAttributes::Since(last_key);
    }

    /// Insists on a focus whose application did not answer in time.
    pub fn insist(&mut self, is_announced: bool, now: Instant) {
        self.is_unannounced |= !is_announced;
        if self.state == State::Idle {
            self.retry(now, MAXIMUM_RETRIES);
        }
    }

    /// Tells whether the data of the focus is still on its way.
    #[must_use]
    pub fn is_asked(&self) -> bool {
        self.state != State::Idle
    }

    /// Tells whether the focus is the same and only waits for the data that a loss took away.
    #[must_use]
    pub fn is_confirming(&self) -> bool {
        self.is_asked() && self.is_after_loss
    }

    /// Tells whether nobody has said the focus yet.
    #[must_use]
    pub const fn is_unannounced(&self) -> bool {
        self.is_unannounced
    }

    /// The focus is said now, whole, or the user is told that it cannot be read.
    pub const fn note_told(&mut self) {
        self.is_unannounced = false;
        self.attributes = MissingAttributes::No;
    }

    /// Tells once whether the attributes that were missing have to be said. A later key leaves them out.
    pub fn take_late_attributes(&mut self, last_key: Option<u32>) -> bool {
        std::mem::take(&mut self.attributes) == MissingAttributes::Since(last_key)
    }

    // Leave the next question for later, while there are attempts.
    fn retry(&mut self, time: Instant, maximum: u8) {
        self.state = if self.attempts < maximum {
            State::Waiting(time)
        } else {
            State::Idle
        };
        self.attempts = self.attempts.saturating_add(1);
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // Ask as many times as it is allowed, with always the same reply, and count them.
    fn asked(questions: &mut FocusQuestions, reply: FocusReply, is_unknown: bool) -> u8 {
        let mut now = Instant::now();
        let mut count = 0;
        questions.insist(false, now);
        while questions.is_asked() {
            assert_eq!(questions.turn(now), QuestionTurn::Send);
            assert!(!questions.follow(FocusReply::InProgress, is_unknown, now));
            assert_eq!(questions.turn(now), QuestionTurn::Collect);
            assert!(questions.follow(reply, is_unknown, now));
            assert_eq!(questions.turn(now), QuestionTurn::Nothing);
            now += RETRY_DELAY;
            count += 1;
        }
        count
    }

    // A busy application is asked several times, but not for ever, and one that refuses ends sooner.
    #[test]
    fn the_questions_end() {
        let count = |reply, is_unknown| asked(&mut FocusQuestions::default(), reply, is_unknown);
        assert_eq!(count(FocusReply::TimedOut, true), MAXIMUM_RETRIES);
        assert_eq!(count(FocusReply::Ended, true), MAXIMUM_REFUSALS);
        assert_eq!(count(FocusReply::Ended, false), 1);
    }

    // What a page tells of the focus came after it was said, and is added unless the user went on.
    #[test]
    fn late_attributes_are_told_once_and_only_after_the_same_key() {
        for (later_key, expected) in [(Some(7), true), (Some(8), false), (None, false)] {
            let mut questions = FocusQuestions::default();
            assert!(!questions.take_late_attributes(Some(7)));
            questions.note_missing_attributes(Some(7));
            // another reason to insist does not forget them
            questions.insist(true, Instant::now());
            assert_eq!(questions.take_late_attributes(later_key), expected);
            assert!(!questions.take_late_attributes(later_key));
        }
        // the whole focus already has them
        let mut questions = FocusQuestions::default();
        questions.note_missing_attributes(None);
        questions.insist(false, Instant::now());
        questions.note_told();
        assert!(!questions.is_unannounced() && !questions.take_late_attributes(None));
    }

    // Events were lost while nobody had said the focus yet.
    #[test]
    fn a_loss_asks_again_and_keeps_what_was_not_said() {
        let now = Instant::now();
        let mut questions = FocusQuestions::default();
        questions.insist(false, now);
        questions.follow(FocusReply::InProgress, true, now);
        assert!(questions.is_asked() && !questions.is_confirming());
        questions.note_loss(now);
        assert!(questions.is_confirming() && questions.is_unannounced());
        assert_eq!(questions.turn(now), QuestionTurn::Send);
        questions.follow(FocusReply::InProgress, true, now);
        questions = FocusQuestions::default();
        assert!(!questions.is_asked() && !questions.is_unannounced());
    }
}
