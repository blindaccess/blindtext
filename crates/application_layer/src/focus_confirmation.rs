//! Whether an object that may have the focus really has it, before the reader goes there.
//!
//! The focus of an event that was lost, of a search or of the start of the reader is only a candidate. This
//! piece keeps it and decides when to ask, when to insist and when to stop: the question and its answer are
//! of the caller.

use std::time::{Duration, Instant};

use domain::{ObjectAddress, ReferenceObject};

/// How long the reader insists before it says that nobody can confirm the focus.
const LONGEST_CONFIRMATION: Duration = Duration::from_secs(6);
/// Pause before asking again an application that had no room for the question, or gave no answer.
const PAUSE_TO_ASK: Duration = Duration::from_millis(50);

/// Where a candidate came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusMoment {
    /// Nanoseconds of the clock of the measurements.
    pub delivered_ns: u64,
    /// When the bus gave it.
    pub time_bus: Instant,
}

/// The object that is being confirmed.
#[derive(Clone, Copy, Debug)]
struct Candidate {
    object: ObjectAddress,
    moment: FocusMoment,
    since: Instant,
    /// When to ask again, if there is no question on its way.
    ask_at: Option<Instant>,
}

/// What to do now about the candidate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmationTurn {
    Nothing,
    Ask,
    Collect,
    /// Its application has gone, and leaves no focus.
    Leave,
    /// Nobody confirmed nor denied it in time, and the user has to know.
    GiveUp,
}

/// The candidate to have the focus, if there is one.
#[derive(Debug, Default)]
pub struct FocusConfirmation(Option<Candidate>);

impl FocusConfirmation {
    /// Takes a candidate in the place of the one before. One whose name does not fit leaves none.
    pub fn begin(&mut self, object: ReferenceObject<'_>, moment: FocusMoment, now: Instant) {
        self.0 = ObjectAddress::from_reference(object).map(|object| Candidate {
            object,
            moment,
            since: now,
            ask_at: Some(now),
        });
    }

    /// The candidate and where it came from.
    #[must_use]
    pub fn candidate(&self) -> Option<(ObjectAddress, FocusMoment)> {
        self.0.map(|candidate| (candidate.object, candidate.moment))
    }

    /// Tells what to do now. `is_gone` tells whether the application of an object has left.
    pub fn turn(
        &self,
        now: Instant,
        is_gone: impl FnOnce(ReferenceObject<'_>) -> bool,
    ) -> ConfirmationTurn {
        let Some(candidate) = &self.0 else {
            return ConfirmationTurn::Nothing;
        };
        match candidate.ask_at {
            None => ConfirmationTurn::Collect,
            Some(when) if now < when => ConfirmationTurn::Nothing,
            Some(_) if is_gone(candidate.object.as_reference()) => ConfirmationTurn::Leave,
            Some(_) if now.duration_since(candidate.since) < LONGEST_CONFIRMATION => {
                ConfirmationTurn::Ask
            }
            Some(_) => ConfirmationTurn::GiveUp,
        }
    }

    /// Notes that the question went out.
    pub const fn note_sent(&mut self) {
        if let Some(candidate) = &mut self.0 {
            candidate.ask_at = None;
        }
    }

    /// Notes that there was no room for the question, or no answer to it.
    pub fn ask_later(&mut self, now: Instant) {
        if let Some(candidate) = &mut self.0 {
            candidate.ask_at = Some(now + PAUSE_TO_ASK);
        }
    }

    /// Ends with the candidate, confirmed or not. Tells whether there was one.
    pub const fn finish(&mut self) -> bool {
        self.0.take().is_some()
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    const FIELD: ReferenceObject<'static> = ReferenceObject {
        sender: ":1.7",
        file_path: "/field",
    };

    fn begun(object: ReferenceObject<'_>, now: Instant) -> FocusConfirmation {
        let mut confirmation = FocusConfirmation::default();
        let moment = FocusMoment {
            delivered_ns: 5,
            time_bus: now,
        };
        confirmation.begin(object, moment, now);
        confirmation
    }

    // The question goes out at once, and its answer is collected until it comes.
    #[test]
    fn a_candidate_is_asked_and_collected() {
        let now = Instant::now();
        let mut confirmation = begun(FIELD, now);
        assert_eq!(confirmation.turn(now, |_| false), ConfirmationTurn::Ask);
        confirmation.note_sent();
        let later = now + LONGEST_CONFIRMATION * 2;
        // a slow answer is not a reason to leave it, because the question has its own limit
        assert_eq!(
            confirmation.turn(later, |_| true),
            ConfirmationTurn::Collect
        );
        let (object, moment) = confirmation.candidate().unwrap();
        assert_eq!((object.as_reference(), moment.delivered_ns), (FIELD, 5));
        assert!(confirmation.finish() && !confirmation.finish());
        assert_eq!(confirmation.turn(now, |_| false), ConfirmationTurn::Nothing);
    }

    // A busy application is asked again after a pause, but not for ever.
    #[test]
    fn the_reader_insists_for_a_while() {
        let start = Instant::now();
        let mut now = start;
        let mut confirmation = begun(FIELD, now);
        while confirmation.turn(now, |_| false) == ConfirmationTurn::Ask {
            confirmation.ask_later(now);
            assert_eq!(confirmation.turn(now, |_| false), ConfirmationTurn::Nothing);
            now += PAUSE_TO_ASK;
        }
        assert_eq!(confirmation.turn(now, |_| false), ConfirmationTurn::GiveUp);
        assert_eq!(now.duration_since(start), LONGEST_CONFIRMATION);
    }

    // An application that has gone leaves no focus, and there is nothing to say of it.
    #[test]
    fn an_application_that_left_is_not_asked() {
        let now = Instant::now();
        let mut confirmation = begun(FIELD, now);
        confirmation.ask_later(now);
        let later = now + LONGEST_CONFIRMATION;
        let is_gone = |object: ReferenceObject<'_>| object == FIELD;
        assert_eq!(confirmation.turn(later, is_gone), ConfirmationTurn::Leave);
    }

    // The beginning of a long path would name another object.
    #[test]
    fn a_cut_name_leaves_no_candidate() {
        let path = "/long".repeat(60);
        let object = ReferenceObject {
            file_path: &path,
            ..FIELD
        };
        assert!(begun(object, Instant::now()).candidate().is_none());
    }
}
