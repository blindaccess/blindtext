//! Asks once more for the text of a place that an application did not give, so that an arrow always
//! has an answer.

use crate::LoopError;
use application_layer::queries::AskedText;
use std::time::{Duration, Instant};

use messages::command_notice::CommandNotice;

use super::{MovementCursor, Navigation, ReaderLoop};

/// Pause before asking again when there is no room for another question.
const PAUSE: Duration = Duration::from_millis(20);
/// Longest time to wait for that room.
const LONGEST_WAIT: Duration = Duration::from_secs(1);

/// The last place that was asked, and what has happened with its question.
#[derive(Default)]
pub(super) struct Insistence {
    place: Option<(MovementCursor, Navigation)>,
    since: Option<Instant>,
    ask_at: Option<Instant>,
    /// It was already left without an answer once.
    is_second: bool,
}

impl Insistence {
    // Keep the place that is asked now.
    pub(super) fn note(&mut self, movement: MovementCursor, navigation: Navigation) {
        self.place = Some((movement, navigation));
        self.since.get_or_insert_with(Instant::now);
        self.ask_at = None;
    }

    // Leave the question for when there is room.
    pub(super) fn ask_later(&mut self) {
        self.ask_at = Some(Instant::now() + PAUSE);
    }

    fn is_over(&self, now: Instant) -> bool {
        self.since
            .is_some_and(|since| now.duration_since(since) > LONGEST_WAIT)
    }
}

impl ReaderLoop {
    // Ask again when it is time, or say that there is no text.
    pub(super) fn insist_on_place(&mut self) -> Result<(), LoopError> {
        let now = Instant::now();
        let insistence = &mut self.spoken_text.insistence;
        if insistence.ask_at.take_if(|when| *when <= now).is_none() {
            return Ok(());
        }
        if insistence.is_over(now) {
            return self.give_up_place();
        }
        self.ask_place_again();
        Ok(())
    }

    // The application did not answer. It may only have been busy, so it is asked once more.
    pub(super) fn insist_without_answer(&mut self) -> Result<(), LoopError> {
        if !self.spoken_text.request.is_unanswered() {
            return Ok(());
        }
        if std::mem::replace(&mut self.spoken_text.insistence.is_second, true) {
            return self.give_up_place();
        }
        self.ask_place_again();
        Ok(())
    }

    fn ask_place_again(&mut self) {
        let before = std::mem::take(&mut self.spoken_text.insistence);
        let Some((movement, navigation)) = before.place else {
            return;
        };
        self.request_place(movement, navigation);
        let insistence = &mut self.spoken_text.insistence;
        if insistence.place.is_some() {
            (insistence.since, insistence.is_second) = (before.since, before.is_second);
        }
    }

    fn give_up_place(&mut self) -> Result<(), LoopError> {
        self.spoken_text.insistence = Insistence::default();
        self.say_command_notice(CommandNotice::Unavailable)
    }
}
