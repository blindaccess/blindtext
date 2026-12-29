//! Letters that a stopped application delivers all together.
//!
//! Each letter cuts the one before, because the person already typed another one. When the
//! application was stopped and delivers several at once, nobody heard the ones before: they are said
//! one after the other, until a key cuts them.

use std::time::{Duration, Instant};

use super::ConfirmedLetter;

/// In less than this nobody understands a letter.
const TOO_SOON: Duration = Duration::from_millis(100);

/// The last letter that was said, and the one that the voice has no room for.
#[derive(Debug, Default)]
pub struct LateLetters {
    /// When the last letter was ordered, in both clocks.
    last: Option<(Instant, u64)>,
    /// The next letter, while the voice has no room for it.
    held: Option<ConfirmedLetter>,
    /// The voice had no room for the letter that was just tried, and what was its last order.
    refused: Option<Instant>,
    /// The same for the letter that is tried now, if it had to wait.
    waited: Option<Instant>,
}

impl LateLetters {
    /// Remembers when the letter of now was ordered.
    pub const fn note_said(&mut self, ordered: Instant, ordered_ns: u64) {
        self.last = Some((ordered, ordered_ns));
    }

    /// The voice had no room for the letter, and this was its last order.
    pub const fn refuse(&mut self, last_order: Instant) {
        self.refused = Some(last_order);
    }

    /// What was refused before does not count for the letter that is tried now.
    pub const fn forget_refusal(&mut self) {
        self.refused = None;
    }

    /// Tells whether the voice had no room for what was tried last.
    pub const fn take_refusal(&mut self) -> bool {
        self.refused.take().is_some()
    }

    /// Keeps a letter that found no room, and tells whether it did.
    pub fn hold_refused(&mut self, letter: &ConfirmedLetter) -> bool {
        self.waited = self.refused.take();
        self.held = self.waited.map(|_| *letter);
        self.held.is_some()
    }

    /// Tells whether a letter waits for room.
    #[must_use]
    pub const fn has_held(&self) -> bool {
        self.held.is_some()
    }

    /// Takes the letter that waits for room.
    pub const fn take_held(&mut self) -> Option<ConfirmedLetter> {
        self.held.take()
    }

    /// Tells whether a letter goes after the last one instead of cutting it. `is_uncut` tells if the voice
    /// still says that one.
    pub fn goes_after(
        &self,
        typed_ns: Option<u64>,
        (last_order, now): (Instant, Instant),
        is_uncut: impl FnOnce() -> bool,
    ) -> bool {
        // something else was said while the letter waited, so it must not cut it
        if self.waited.is_some_and(|order| order != last_order) {
            return true;
        }
        let Some(((ordered, ordered_ns), typed_ns)) = self.last.zip(typed_ns) else {
            return false;
        };
        let since_last = now.saturating_duration_since(ordered);
        ordered == last_order
            && is_late(typed_ns, ordered_ns, since_last, self.waited.is_some())
            && is_uncut()
    }
}

// Tell whether a letter was typed before the last one was said, and would leave it without sound.
fn is_late(typed_ns: u64, last_ns: u64, since_last: Duration, waited: bool) -> bool {
    typed_ns < last_ns && (waited || since_last < TOO_SOON)
}

#[cfg(test)]
mod test_suite {
    use domain::{ObjectAddress, ReferenceObject};

    use super::*;

    fn letter() -> ConfirmedLetter {
        let source = ReferenceObject {
            sender: ":1.7",
            file_path: "/field",
        };
        ConfirmedLetter {
            character: 'a',
            cause: 1,
            hour: Instant::now(),
            place: 0,
            source: ObjectAddress::from_reference(source).unwrap(),
        }
    }

    // A letter goes after another one only if it was typed before hearing it and comes at once.
    #[test]
    fn only_the_letters_that_come_together_wait_for_each_other() {
        let order = Instant::now();
        let soon = order + Duration::from_millis(2);
        let later = order + Duration::from_millis(150);
        let mut late = LateLetters::default();
        let after = |late: &LateLetters, typed, now, uncut| {
            late.goes_after(Some(typed), (order, now), || uncut)
        };
        assert!(!after(&late, 10, soon, true));
        late.note_said(order, 900);
        assert!(after(&late, 10, soon, true));
        // a key already cut it, or it was typed after hearing it, or some time went by
        assert!(!after(&late, 10, soon, false));
        assert!(!after(&late, 901, soon, true));
        assert!(!after(&late, 10, later, true));
        assert!(!late.goes_after(None, (order, soon), || true));
        // something else was said after it
        assert!(!late.goes_after(Some(10), (soon, soon), || true));
        // one that had to wait goes after it, however long it was
        late.refuse(order);
        assert!(late.hold_refused(&letter()));
        assert!(after(&late, 10, later, true));
    }

    // A letter without room is tried again, also the first one, and never cuts what was said later.
    #[test]
    fn a_refused_letter_waits_for_its_turn() {
        let order = Instant::now();
        let later = order + TOO_SOON;
        let mut late = LateLetters::default();
        let lost_its_turn =
            |late: &LateLetters, last| late.goes_after(None, (last, later), || false);
        assert!(!late.hold_refused(&letter()) && !late.has_held());
        late.refuse(order);
        assert!(late.hold_refused(&letter()) && late.has_held());
        assert_eq!(late.take_held().unwrap().character, 'a');
        assert!(!lost_its_turn(&late, order));
        assert!(lost_its_turn(&late, later));
        // once it is said, nothing waits any more
        assert!(!late.hold_refused(&letter()) && !late.has_held());
        assert!(!lost_its_turn(&late, later));
        late.refuse(order);
        late.forget_refusal();
        assert!(!late.take_refusal());
    }
}
