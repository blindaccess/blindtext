//! Asks once more for the text of a place that an application did not give, so that an arrow always
//! has an answer.

use std::time::{Duration, Instant};

use super::PlaceAsked;

/// Pause before asking again when there is no room for another question.
const PAUSE: Duration = Duration::from_millis(20);
/// Longest time to wait for that room.
const LONGEST_WAIT: Duration = Duration::from_secs(1);

/// What to do about a place whose text has not come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsistenceTurn {
    Nothing,
    Again,
    GiveUp,
}

/// The last place that was asked, and what has happened with its question.
#[derive(Clone, Copy, Debug, Default)]
pub struct Insistence {
    place: Option<PlaceAsked>,
    since: Option<Instant>,
    ask_at: Option<Instant>,
    /// It was already left without an answer once.
    is_second: bool,
}

impl Insistence {
    /// Keeps the place that is asked now.
    pub fn note(&mut self, place: PlaceAsked, now: Instant) {
        self.place = Some(place);
        self.since.get_or_insert(now);
        self.ask_at = None;
    }

    /// Leaves the question for when there is room.
    pub fn ask_later(&mut self, now: Instant) {
        self.ask_at = Some(now + PAUSE);
    }

    /// What to do now about a question that found no room.
    pub fn turn(&mut self, now: Instant) -> InsistenceTurn {
        if self.ask_at.take_if(|when| *when <= now).is_none() {
            return InsistenceTurn::Nothing;
        }
        let is_over = self
            .since
            .is_some_and(|since| now.duration_since(since) > LONGEST_WAIT);
        if is_over {
            InsistenceTurn::GiveUp
        } else {
            InsistenceTurn::Again
        }
    }

    /// The application did not answer. It may only have been busy, so it is asked once more.
    pub const fn note_unanswered(&mut self) -> InsistenceTurn {
        if std::mem::replace(&mut self.is_second, true) {
            InsistenceTurn::GiveUp
        } else {
            InsistenceTurn::Again
        }
    }

    /// The place to ask again.
    #[must_use]
    pub const fn place(&self) -> Option<PlaceAsked> {
        self.place
    }

    /// Counts this question with the ones before it, if it was asked.
    pub const fn go_on(&mut self, before: &Self) {
        if self.place.is_some() {
            self.since = before.since;
            self.is_second = before.is_second;
        }
    }
}
