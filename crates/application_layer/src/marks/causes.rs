//! The number that ties what the reader says to the key or the event that caused it.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// How long after its own answer the notice of a key may arrive: nobody reacts that fast.
const LATE_KEY_NS: u64 = 20_000_000;

/// The cause generator, shared by the input thread and the loop.
#[derive(Debug, Default)]
pub struct Causes {
    last_item: AtomicU32,
    /// When the loop opened its last announcement; zero once a key took it.
    answer_ns: AtomicU64,
}

impl Causes {
    /// A new generator, ready to share.
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// The next cause: never zero and never repeated (zero means "no cause").
    #[must_use]
    pub fn following(&self) -> u32 {
        loop {
            let cause = self
                .last_item
                .fetch_add(1, Ordering::Relaxed)
                .wrapping_add(1);
            if cause != 0 {
                return cause;
            }
        }
    }

    /// The announcement that is said now begins at this moment.
    pub fn open_answer(&self, now_ns: u64) {
        self.answer_ns.store(now_ns, Ordering::Release);
    }

    /// Whether the key that arrives now finds its own answer already open. Each announcement
    /// answers one key: the next one cuts it.
    pub fn take_answer(&self, arrival_ns: u64) -> bool {
        let opened = self.answer_ns.swap(0, Ordering::AcqRel);
        opened != 0 && arrival_ns.saturating_sub(opened) <= LATE_KEY_NS
    }
}

/// A key that cut the voice: its cause and the time it arrived, from the run's zero hour.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Key {
    pub cause: u32,
    pub arrival_ns: u64,
    /// What it caused was already being said, so nothing else belongs to it.
    pub answered: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    // The counter goes round without giving two keys one cause.
    #[test]
    fn causes_stay_apart_when_the_counter_goes_round() {
        let causes = Causes::new();
        causes.last_item.store(u32::MAX - 1, Ordering::Relaxed);
        let given = [causes.following(), causes.following(), causes.following()];
        assert_eq!(given, [u32::MAX, 1, 2]);
    }

    // The announcement may open while another thread takes the time of the key.
    #[test]
    fn only_a_key_right_after_the_announcement_is_its_late_notice() {
        let causes = Causes::new();
        let opened = 1_000_000_000;
        let taken = |arrival_ns| {
            causes.open_answer(opened);
            causes.take_answer(arrival_ns)
        };
        assert!(taken(opened - 1_000));
        assert!(taken(opened + LATE_KEY_NS));
        assert!(!taken(opened + LATE_KEY_NS + 1));
    }
}
