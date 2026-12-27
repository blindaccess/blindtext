//! Letters that a stopped application delivers all together.
//!
//! Each letter cuts the one before, because the person already typed another one. When the
//! application was stopped and delivers several at once, nobody heard the ones before: they are said
//! one after the other, until a key cuts them.

use std::time::{Duration, Instant};

use infrastructure_audio::MarkAudio;

use super::EchoVerified;
use crate::screen_reader::event_loop::ReaderLoop;

/// In less than this nobody understands a letter.
const TOO_SOON: Duration = Duration::from_millis(100);

#[derive(Default)]
pub(in super::super) struct LateLetters {
    last: Option<LastLetter>,
    /// The next letter, while the voice has no room for it.
    pub(super) held: Option<EchoVerified>,
    /// The voice had no room for the letter that was just tried.
    refused: bool,
    /// The letter that is tried now had to wait.
    waited: bool,
}

/// The last letter that was said.
struct LastLetter {
    ordered: Instant,
    ordered_ns: u64,
    voice: Option<MarkAudio>,
}

// Tell whether a letter was typed before the last one was said, and would leave it without sound.
fn is_late(typed_ns: u64, last_ns: u64, since_last: Duration, waited: bool) -> bool {
    typed_ns < last_ns && (waited || since_last < TOO_SOON)
}

impl LateLetters {
    // Keep a letter that found no room, and tell whether it did.
    pub(super) fn hold_refused(&mut self, echo: EchoVerified) -> bool {
        let refused = std::mem::take(&mut self.refused);
        self.waited = refused;
        self.held = refused.then_some(echo);
        refused
    }
}

impl ReaderLoop {
    // Tell whether the letter of a key goes after the last one instead of cutting it.
    pub(in super::super) fn goes_after_last_letter(&self, cause: u32) -> bool {
        let late = &self.confirmed_echo.late;
        let Some((last, typed_ns)) = late.last.as_ref().zip(self.origin_state.arrival_of(cause))
        else {
            return false;
        };
        last.ordered == self.last_order
            && last
                .voice
                .as_ref()
                .is_some_and(|mark| self.voice.voice_uncut(mark))
            && is_late(
                typed_ns,
                last.ordered_ns,
                last.ordered.elapsed(),
                late.waited,
            )
    }

    // Remember the letter that was just ordered.
    pub(in super::super) fn note_letter_said(&mut self) {
        self.confirmed_echo.late.last = Some(LastLetter {
            ordered: self.last_order,
            ordered_ns: self.indicator.now_ns(),
            voice: self.voice.mark_of_now(),
        });
    }

    // The voice has no room: the letter waits.
    pub(in super::super) const fn refuse_letter(&mut self) {
        self.confirmed_echo.late.refused = true;
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // A letter goes after another one only if it was typed before hearing it and comes at once.
    #[test]
    fn only_the_letters_that_come_together_wait_for_each_other() {
        let at_once = Duration::from_millis(2);
        assert!(is_late(10, 900, at_once, false));
        assert!(!is_late(901, 900, at_once, false));
        assert!(!is_late(10, 900, Duration::from_millis(150), false));
        assert!(is_late(10, 900, Duration::from_millis(150), true));
    }
}
