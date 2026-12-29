//! Letters that a stopped application delivers all together.
//!
//! Each letter cuts the one before, because the person already typed another one. When the
//! application was stopped and delivers several at once, nobody heard the ones before: they are said
//! one after the other, until a key cuts them.

use std::error::Error;
use std::time::{Duration, Instant};

use infrastructure_audio::MarkAudio;

#[cfg(test)]
use super::Destination;
use super::EchoVerified;
use crate::screen_reader::event_loop::ReaderLoop;
use crate::screen_reader::event_loop::source_items::unsaid::Scope;

/// In less than this nobody understands a letter.
const TOO_SOON: Duration = Duration::from_millis(100);

#[derive(Default)]
pub(in super::super) struct LateLetters {
    last: Option<LastLetter>,
    /// The next letter, while the voice has no room for it.
    pub(super) held: Option<EchoVerified>,
    /// The voice had no room for the letter that was just tried, and what was its last order.
    pub(super) refused: Option<Instant>,
    /// The same for the letter that is tried now, if it had to wait.
    waited: Option<Instant>,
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
        self.waited = self.refused.take();
        self.held = self.waited.map(|_| echo);
        self.held.is_some()
    }

    // Tell whether something else was said while the letter waited, so the letter must not cut it.
    fn lost_its_turn(&self, last_order: Instant) -> bool {
        self.waited.is_some_and(|order| order != last_order)
    }
}

impl ReaderLoop {
    // Tell whether the letter of a key goes after the last one instead of cutting it.
    pub(in super::super) fn goes_after_last_letter(&self, cause: u32) -> bool {
        let late = &self.confirmed_echo.late;
        if late.lost_its_turn(self.last_order) {
            return true;
        }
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
                late.waited.is_some(),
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

    /// Says the armed echo. Without room for it, it waits in its field until another key.
    pub(in super::super) fn say_or_keep_echo(
        &mut self,
        cause: u32,
        follows: bool,
    ) -> Result<(), Box<dyn Error>> {
        self.confirmed_echo.forget_refusal();
        let waits = |focus| {
            let unsaid = &self.announcement.unsaid;
            unsaid.waits_in(Scope::Object(focus)) || unsaid.waits_in(Scope::Echo(focus))
        };
        if follows && self.focus_current().is_some_and(waits) {
            // it goes after the one that already waits for its place
            self.refuse_letter();
        } else {
            self.order_echo(cause, None, follows)?;
        }
        self.keep_refused_echo();
        Ok(())
    }

    // Leave for later the armed echo that the voice has just refused, while its field has the focus.
    pub(in super::super) fn keep_refused_echo(&mut self) {
        let is_refused = self.confirmed_echo.take_refusal();
        if let Some(focus) = self.focus_current().filter(|_| is_refused) {
            self.keep_unsaid_notice(Scope::Echo(focus), self.phrase.clone().as_str());
        }
    }

    // The voice has no room: the letter waits.
    pub(in super::super) const fn refuse_letter(&mut self) {
        self.confirmed_echo.late.refused = Some(self.last_order);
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

    // A letter without room is tried again, also the first one, and never cuts what was said later.
    #[test]
    fn a_refused_letter_waits_for_its_turn() {
        let echo = || EchoVerified {
            character: 'a',
            cause: 1,
            hour: Instant::now(),
            item_position: 0,
            source: Destination::new_item(),
        };
        let order = Instant::now();
        let mut late = LateLetters::default();
        assert!(!late.hold_refused(echo()) && late.held.is_none());
        late.refused = Some(order);
        assert!(late.hold_refused(echo()));
        assert_eq!(late.held.take().unwrap().character, 'a');
        assert!(!late.lost_its_turn(order));
        assert!(late.lost_its_turn(order + TOO_SOON));
        // once it is said, nothing waits any more
        assert!(!late.hold_refused(echo()) && late.held.is_none());
        assert!(!late.lost_its_turn(order + TOO_SOON));
    }
}
