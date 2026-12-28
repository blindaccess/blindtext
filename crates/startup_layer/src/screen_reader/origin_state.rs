//! The origin of each cause: where the identifier that runs through all stages comes from.
//!
//! A cause is the key or event that originated a phrase. All come from a single atomic generator,
//! so two different causes never share a number, whatever their source. When a key arrives first,
//! the input thread gives it its cause and notes it in a ring; the loop, when handling the focus,
//! the cursor text or the echo that this key provoked, adopts the same cause, and so the key, the
//! event, the decision, the text, the voice order and the first audible frame are tied to the same
//! number. None of this reserves memory or takes locks on the fast path: the generator is an atomic
//! counter and the recents are a fixed array.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use concurrency::{Consumer, Reading};

/// How many recent keys the loop remembers in order to tie to them what they caused.
const RECENT: usize = 8;
/// How many per-key cuts the loop can have seen and not yet handled; the input ring has the same
/// capacity.
const PER_HANDLE: usize = 256;
/// How long after a key what it caused may arrive, in nanoseconds: one second.
const VALIDITY_SOURCE_NS: u64 = 1_000_000_000;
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
    pub fn new_items() -> Arc<Self> {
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

/// A recent key and whether something has already been attributed to it.
#[derive(Clone, Copy, Debug, Default)]
struct Recent {
    key_button: Key,
    claimed_item: bool,
}

/// The origin of the causes on the loop's side.
pub struct Origin {
    causes: Arc<Causes>,
    keycaps: Option<Consumer<Key>>,
    latest: [Recent; RECENT],
    list_head: usize,
    /// Keys already seen in the ring whose cut the loop has not yet handled, in order.
    per_handle: [Key; PER_HANDLE],
    startup_state: usize,
    length: usize,
    /// The cause of the last key that cut, for that character's echo.
    last_item: u32,
    /// The key that the loop handles now. Those that wait may already be among the last ones.
    current: Option<Key>,
}

impl Origin {
    /// An origin with its own generator and no keys.
    #[must_use]
    pub fn new_item() -> Self {
        Self {
            causes: Causes::new_items(),
            keycaps: None,
            latest: [Recent::default(); RECENT],
            list_head: 0,
            per_handle: [Key::default(); PER_HANDLE],
            startup_state: 0,
            length: 0,
            last_item: 0,
            current: None,
        }
    }

    /// Uses the generator shared with the input thread and the ring where it notes its keys.
    #[must_use]
    pub fn with_keys(mut self, causes: Arc<Causes>, keycaps: Consumer<Key>) -> Self {
        self.causes = causes;
        self.keycaps = Some(keycaps);
        self
    }

    /// Swaps the key ring for that of a reopened input (f08.002); the cause generator is the same,
    /// so causes still do not repeat. The unhandled keys of the previous input are forgotten, so
    /// they do not shift the order of the new ones.
    pub fn replace_keys(&mut self, keycaps: Consumer<Key>) {
        self.keycaps = Some(keycaps);
        self.length = 0;
        // nothing that comes now was caused by a key of the previous input
        self.latest = [Recent::default(); RECENT];
        self.current = None;
        self.last_item = 0;
    }

    /// A new cause, with no key behind it.
    #[must_use]
    pub fn new_instance(&self) -> u32 {
        self.causes.following()
    }

    /// Moves the keys the input thread noted to the recents list and to the list of cuts to handle.
    /// It is done before looking up the origin of an event, so that a key that arrived in the same
    /// pass as what it caused is not lost.
    fn move_forward(&mut self) {
        while let Some(Reading::Element(key_button)) = self.keycaps.as_mut().map(Consumer::receive)
        {
            self.latest[self.list_head] = Recent {
                key_button,
                claimed_item: key_button.answered,
            };
            self.list_head = (self.list_head + 1) % RECENT;
            if self.length < PER_HANDLE {
                self.per_handle[(self.startup_state + self.length) % PER_HANDLE] = key_button;
                self.length += 1;
            }
        }
    }

    /// The loop learned of a key cut: it takes the cause the input thread gave it, in the same
    /// order. If no key is noted (the ring filled up), it gives a new cause.
    pub fn key_cut(&mut self) -> u32 {
        self.move_forward();
        self.current = (self.length > 0).then(|| self.per_handle[self.startup_state]);
        let cause = match self.current {
            Some(key) => {
                self.startup_state = (self.startup_state + 1) % PER_HANDLE;
                self.length -= 1;
                key.cause
            }
            None => self.causes.following(),
        };
        self.last_item = cause;
        cause
    }

    /// The echo of the character just written: it belongs to the last key and is attributed to it.
    pub fn claim_last(&mut self) -> u32 {
        let cause = self.last_item;
        self.claim(cause);
        cause
    }

    /// Attributes an editing action to the key that started the change.
    pub(super) fn claim_key_of_edition(&mut self) -> Option<Key> {
        self.claim_last();
        self.last_key()
    }

    pub(super) fn last_key(&self) -> Option<Key> {
        self.key_of(self.last_item)
    }

    /// When the key of a cause arrived, while it is among the last ones.
    pub(super) fn arrival_of(&self, cause: u32) -> Option<u64> {
        self.key_of(cause).map(|key| key.arrival_ns)
    }

    // The recent key that was given this cause.
    fn key_of(&self, cause: u32) -> Option<Key> {
        self.current
            .into_iter()
            .chain(self.latest.iter().map(|recent| recent.key_button))
            .find(|key_button| key_button.cause != 0 && key_button.cause == cause)
    }

    /// What the most recent unattributed key caused, arrived up to one second before `hora_ns`,
    /// adopts its cause; if there is no such key, the cause is new. A key causes only one thing:
    /// the first one that claims it keeps it.
    pub fn of_source(&mut self, time_ns: u64) -> u32 {
        self.move_forward();
        // oldest first, so that of two keys of the same time the later one wins
        let (newer, older) = self.latest.split_at(self.list_head);
        let better = older
            .iter()
            .chain(newer)
            .filter(|r| r.key_button.cause != 0 && !r.claimed_item)
            .filter(|r| r.key_button.arrival_ns <= time_ns)
            .filter(|r| time_ns - r.key_button.arrival_ns <= VALIDITY_SOURCE_NS)
            .max_by_key(|r| r.key_button.arrival_ns)
            .map(|r| r.key_button.cause);
        match better {
            Some(cause) => {
                self.claim(cause);
                cause
            }
            None => self.causes.following(),
        }
    }

    /// Opens an announcement: the notice of the key behind it may still be on its way.
    pub fn open_answer(&self, now_ns: u64) {
        self.causes.answer_ns.store(now_ns, Ordering::Release);
    }

    /// Whether an effect still belongs to the focus delivered at `focus_ns`: it came soon after
    /// it and no later key waits for its own effect.
    pub fn follows(&mut self, focus_ns: u64, delivered_ns: u64) -> bool {
        self.move_forward();
        let soon = delivered_ns.saturating_sub(focus_ns) <= VALIDITY_SOURCE_NS;
        soon && !self.latest.iter().any(|recent| {
            !recent.claimed_item
                && recent.key_button.cause != 0
                && recent.key_button.arrival_ns > focus_ns
        })
    }

    pub(super) fn claim(&mut self, cause: u32) {
        for recent in &mut self.latest {
            if recent.key_button.cause == cause {
                recent.claimed_item = true;
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;
    use concurrency::create_ring;

    fn key(cause: u32, arrival_ns: u64) -> Key {
        Key {
            cause,
            arrival_ns,
            answered: false,
        }
    }

    fn source_with(keycaps: &[Key]) -> Origin {
        let causes = Causes::new_items();
        let (mut producer, consumer) = create_ring(16).unwrap();
        for key_button in keycaps {
            producer.transmit_message(*key_button).unwrap();
        }
        Origin::new_item().with_keys(causes, consumer)
    }

    #[test]
    fn generator_neither_repeats_nor_returns_zero() {
        let causes = Causes::new_items();
        let a = causes.following();
        let b = causes.following();
        assert!(a != 0 && b != 0 && a != b);
    }

    // The counter goes round without giving two keys one cause, and the last key still wins.
    #[test]
    fn causes_stay_apart_when_the_counter_goes_round() {
        let causes = Causes::new_items();
        causes.last_item.store(u32::MAX - 1, Ordering::Relaxed);
        let given = [causes.following(), causes.following(), causes.following()];
        assert_eq!(given, [u32::MAX, 1, 2]);
        let mut origin = source_with(&[key(u32::MAX, 10), key(1, 20), key(2, 30)]);
        assert_eq!(origin.of_source(40), 2);
        let mut origin = source_with(&[key(u32::MAX, 10), key(1, 10)]);
        assert_eq!(origin.of_source(40), 1);
    }

    #[test]
    fn keys_of_a_closed_input_do_not_shift_the_new_ones() {
        let mut origin_state = source_with(&[key(1, 1_000), key(2, 2_000), key(3, 3_000)]);
        assert_eq!(origin_state.key_cut(), 1);
        let (mut producer, consumer) = create_ring(16).unwrap();
        producer.transmit_message(key(9, 4_000)).unwrap();
        origin_state.replace_keys(consumer);
        assert_eq!(origin_state.key_cut(), 9);
    }

    // What comes after the input was opened again is not of a key from before.
    #[test]
    fn a_new_input_forgets_the_keys_of_the_one_before() {
        let mut origin_state = source_with(&[key(7, 1_000)]);
        assert_eq!(origin_state.key_cut(), 7);
        let (_producer, consumer) = create_ring::<Key>(4).unwrap();
        origin_state.replace_keys(consumer);
        assert_eq!(origin_state.last_key(), None);
        assert_ne!(origin_state.of_source(2_000), 7);
    }

    #[test]
    fn focus_adopts_cause_of_the_key_that_triggered_it() {
        let mut origin_state = source_with(&[key(7, 1_000)]);
        assert_eq!(origin_state.key_cut(), 7);
        assert_eq!(origin_state.of_source(5_000_000), 7);
    }

    #[test]
    fn each_key_triggers_one_action() {
        let mut origin_state = source_with(&[key(7, 1_000)]);
        origin_state.key_cut();
        assert_eq!(origin_state.of_source(2_000), 7);
        assert_ne!(origin_state.of_source(3_000), 7);
    }

    #[test]
    fn echo_claims_key_before_focus_can_take_it() {
        let mut origin_state = source_with(&[key(9, 10)]);
        origin_state.key_cut();
        assert_eq!(origin_state.claim_last(), 9);
        assert_ne!(origin_state.of_source(20), 9);
    }

    #[test]
    fn stale_or_post_event_key_is_not_adopted() {
        let mut origin_state = source_with(&[key(3, 0), key(4, 5_000_000_000)]);
        origin_state.key_cut();
        origin_state.key_cut();
        // Key 3 arrived more than a second ago and key 4 arrived after the event.
        let cause = origin_state.of_source(2_000_000_000);
        assert!(cause != 3 && cause != 4);
    }

    #[test]
    fn latest_of_multiple_keys_wins_without_misattribution() {
        let mut origin_state = source_with(&[key(1, 100), key(2, 200)]);
        origin_state.key_cut();
        origin_state.key_cut();
        assert_eq!(origin_state.of_source(300), 2);
        assert_eq!(origin_state.of_source(300), 1);
    }

    // The loop finds ten keys that it had no time to handle, and each one still has its hour.
    #[test]
    fn a_burst_does_not_lose_the_key_that_is_handled() {
        let keys: Vec<_> = (1..=10)
            .map(|cause| key(cause, u64::from(cause) * 10))
            .collect();
        let mut origin_state = source_with(&keys);
        for expected in &keys {
            assert_eq!(origin_state.key_cut(), expected.cause);
            assert_eq!(origin_state.last_key(), Some(*expected));
            assert_eq!(
                origin_state.arrival_of(expected.cause),
                Some(expected.arrival_ns)
            );
        }
    }

    #[test]
    fn cutoff_gets_new_cause_when_ring_has_no_key() {
        let mut origin_state = source_with(&[]);
        assert_ne!(origin_state.key_cut(), 0);
    }

    #[test]
    fn focus_adopts_key_even_if_its_cutoff_was_not_handled() {
        let mut origin_state = source_with(&[key(5, 100)]);
        // The event is handled before the cut in the same pass.
        assert_eq!(origin_state.of_source(200), 5);
        // Then the cut is handled and takes the same cause for the echo.
        assert_eq!(origin_state.key_cut(), 5);
    }

    #[test]
    fn only_a_key_right_after_the_announcement_is_its_late_notice() {
        let origin_state = source_with(&[]);
        let opened = 1_000_000_000;
        let taken = |arrival_ns| {
            origin_state.open_answer(opened);
            origin_state.causes.take_answer(arrival_ns)
        };
        // The announcement may open while the input thread takes the time of the key.
        assert!(taken(opened - 1_000));
        assert!(taken(opened + LATE_KEY_NS));
        assert!(!taken(opened + LATE_KEY_NS + 1));
    }

    #[test]
    fn announcement_answers_only_one_key() {
        let origin_state = source_with(&[]);
        assert!(!origin_state.causes.take_answer(5));
        origin_state.open_answer(100);
        assert!(origin_state.causes.take_answer(110));
        assert!(!origin_state.causes.take_answer(120));
    }

    #[test]
    fn late_key_causes_nothing_else_but_keeps_its_echo() {
        let mut origin_state = source_with(&[Key {
            answered: true,
            ..key(6, 100)
        }]);
        assert!(origin_state.follows(50, 200));
        assert_ne!(origin_state.of_source(200), 6);
        assert_eq!(origin_state.key_cut(), 6);
        assert_eq!(origin_state.claim_last(), 6);
    }

    #[test]
    fn change_follows_the_focus_until_a_later_key_waits() {
        let mut origin_state = source_with(&[key(1, 100), key(2, 200)]);
        assert!(origin_state.follows(200, 300));
        assert!(!origin_state.follows(150, 300));
        assert_eq!(origin_state.of_source(300), 2);
        assert!(origin_state.follows(150, 300));
        assert!(!origin_state.follows(50, 300));
    }

    #[test]
    fn change_long_after_the_focus_is_its_own_announcement() {
        let mut origin_state = source_with(&[]);
        assert!(origin_state.follows(5, 5 + VALIDITY_SOURCE_NS));
        assert!(!origin_state.follows(5, 6 + VALIDITY_SOURCE_NS));
    }
}
