//! Says that Caps Lock or Num Lock has just changed, because nothing else tells it without seeing.
//!
//! The key brings the state of before, so the new one is known at once. When Caps Lock is the key of
//! the reader, only a double press changes it, and what the lights say after it is what counts.

use std::error::Error;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use domain::{KeyboardLockState, KeyboardLocks, LockKey, ReaderKey};
use infrastructure_wayland::keyboard::EventKeyboard;
use messages::keyboard_locks::lock_changed;

use super::ReaderLoop;

/// The symbols of the keys and the bit of each one in the state of a key.
const CAPS_LOCK: (u32, u32) = (0xFFE5, 0x2);
const NUM_LOCK: (u32, u32) = (0xFF7F, 0x10);
/// Presses closer than this without a release are the same one, repeated by the keyboard.
const REPETITION: Duration = Duration::from_secs(1);
/// What the desktop takes to change the lights after the key.
const LIGHTS: Duration = Duration::from_millis(120);

/// What is remembered of the two keys.
#[derive(Default)]
pub(super) struct LockKeys {
    caps_is_reader: bool,
    /// The last press of each key that has not been released.
    held: [Option<Instant>; 2],
    /// When to look at the lights, and what they said before.
    look_at: Option<Instant>,
    caps_before: KeyboardLockState,
}

// The lock that a symbol changes, and its bit.
const fn lock_of(symbol: u32) -> Option<(LockKey, u32)> {
    if symbol == CAPS_LOCK.0 {
        Some((LockKey::Caps, CAPS_LOCK.1))
    } else if symbol == NUM_LOCK.0 {
        Some((LockKey::Num, NUM_LOCK.1))
    } else {
        None
    }
}

impl LockKeys {
    pub(super) fn starting(reader_key: ReaderKey, now: KeyboardLocks) -> Self {
        Self {
            caps_is_reader: reader_key != ReaderKey::Insert,
            caps_before: now.caps_lock,
            ..Self::default()
        }
    }

    /// Follows a key, and tells which lock it changes and whether it is on from now.
    fn follow(&mut self, key: EventKeyboard, now: Instant) -> Option<(LockKey, bool)> {
        let (lock, bit) = lock_of(key.symbol)?;
        let held = &mut self.held[usize::from(lock == LockKey::Num)];
        if key.released_resource {
            *held = None;
            if self.caps_is_reader && lock == LockKey::Caps {
                self.look_at = Some(now + LIGHTS);
            }
            return None;
        }
        let last = held.replace(now);
        let repeated = last.is_some_and(|last| now.duration_since(last) < REPETITION);
        let of_reader = self.caps_is_reader && lock == LockKey::Caps;
        if of_reader && !repeated {
            self.meet_caps(key.current_status & bit != 0);
        }
        (!repeated && !of_reader).then_some((lock, key.current_status & bit == 0))
    }

    // A state that nobody knew is not a change when it becomes known, so the key tells it first.
    const fn meet_caps(&mut self, is_on: bool) {
        if matches!(
            self.caps_before,
            KeyboardLockState::Unknown | KeyboardLockState::Conflicting
        ) {
            self.caps_before = if is_on {
                KeyboardLockState::On
            } else {
                KeyboardLockState::Off
            };
        }
    }

    /// Whether Caps Lock is on, if the lights say something else than before.
    fn compare(&mut self, now: KeyboardLockState) -> Option<bool> {
        let changed = now != self.caps_before;
        let on = match now {
            KeyboardLockState::On => true,
            KeyboardLockState::Off => false,
            KeyboardLockState::Unknown | KeyboardLockState::Conflicting => return None,
        };
        self.caps_before = now;
        changed.then_some(on)
    }

    pub(super) const fn deadline(&self) -> Option<Instant> {
        self.look_at
    }
}

impl ReaderLoop {
    /// Says the new state of the lock that this key changes.
    pub(super) fn follow_lock_key(&mut self, key: EventKeyboard) -> Result<(), Box<dyn Error>> {
        match self.commands.lock_keys.follow(key, Instant::now()) {
            Some((lock, on)) => self.say_lock(lock, on),
            None => Ok(()),
        }
    }

    /// Looks at the lights once the desktop has had time to change them.
    pub(super) fn check_lock_lights(&mut self) -> Result<(), Box<dyn Error>> {
        let due = self.commands.lock_keys.look_at;
        if due.is_none_or(|due| due > Instant::now()) {
            return Ok(());
        }
        self.commands.lock_keys.look_at = None;
        let locks = self.current_locks();
        match self.commands.lock_keys.compare(locks.caps_lock) {
            Some(on) => self.say_lock(LockKey::Caps, on),
            None => Ok(()),
        }
    }

    /// The locks as the applications see them.
    pub(super) fn current_locks(&self) -> KeyboardLocks {
        let mut locks = infrastructure_input::read_keyboard_locks().unwrap_or_default();
        if let Some(own) = self.own_keyboard_locks() {
            locks.caps_lock = own.caps_lock;
            locks.num_lock = own.num_lock;
        }
        locks
    }

    fn say_lock(&mut self, lock: LockKey, on: bool) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        self.phrase.clear();
        let _ = self
            .phrase
            .write_str(lock_changed(lock, on, self.voice.language()));
        self.say_response_command(cause)
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // A key as the desktop gives it, with the state of before.
    fn key((symbol, _): (u32, u32), released: bool, state: u32) -> EventKeyboard {
        EventKeyboard {
            released_resource: released,
            current_status: state,
            symbol,
            unichar: 0,
            source_code: 0,
        }
    }

    // Each press changes its own lock, whatever the other one is, and a held key counts once.
    #[test]
    fn a_press_changes_its_lock() {
        let mut keys = LockKeys::default();
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let pressed = |which, state| key(which, false, state);
        let mut follow = |key, ms| keys.follow(key, after(ms));
        assert_eq!(
            follow(pressed(CAPS_LOCK, 0x10), 0),
            Some((LockKey::Caps, true))
        );
        assert_eq!(follow(pressed(CAPS_LOCK, 0x12), 500), None);
        assert_eq!(follow(pressed(CAPS_LOCK, 0x12), 530), None);
        assert_eq!(follow(key(CAPS_LOCK, true, 0x12), 600), None);
        assert_eq!(
            follow(pressed(CAPS_LOCK, 0x12), 700),
            Some((LockKey::Caps, false))
        );
        assert_eq!(
            follow(pressed(NUM_LOCK, 0x2), 710),
            Some((LockKey::Num, true))
        );
        // a release that never came does not silence the key
        assert_eq!(
            follow(pressed(NUM_LOCK, 0x10), 1800),
            Some((LockKey::Num, false))
        );
        assert_eq!(follow(pressed((0x61, 0), 0), 1900), None);
        assert_eq!(keys.deadline(), None);
    }

    // As the key of the reader it says nothing until the lights change.
    #[test]
    fn the_reader_key_waits_for_the_lights() {
        let off = KeyboardLocks {
            caps_lock: KeyboardLockState::Off,
            ..KeyboardLocks::default()
        };
        let mut keys = LockKeys::starting(ReaderKey::BothFeminine, off);
        let now = Instant::now();
        assert_eq!(keys.follow(key(CAPS_LOCK, false, 0), now), None);
        assert_eq!(keys.follow(key(CAPS_LOCK, true, 0), now), None);
        assert_eq!(keys.deadline(), Some(now + LIGHTS));
        assert_eq!(keys.compare(KeyboardLockState::Off), None);
        assert_eq!(keys.compare(KeyboardLockState::On), Some(true));
        assert_eq!(keys.compare(KeyboardLockState::Unknown), None);
        assert_eq!(keys.compare(KeyboardLockState::On), None);
        assert_eq!(keys.compare(KeyboardLockState::Off), Some(false));
        let num = keys.follow(key(NUM_LOCK, false, 0), now);
        assert_eq!(num, Some((LockKey::Num, true)));
    }

    // Lights that were not known at startup are not a change after the first shortcut.
    #[test]
    fn a_state_that_becomes_known_is_not_a_change() {
        for before in [KeyboardLockState::Unknown, KeyboardLockState::Conflicting] {
            for (state, same, other) in [
                (0, KeyboardLockState::Off, KeyboardLockState::On),
                (CAPS_LOCK.1, KeyboardLockState::On, KeyboardLockState::Off),
            ] {
                let locks = KeyboardLocks {
                    caps_lock: before,
                    ..KeyboardLocks::default()
                };
                let mut keys = LockKeys::starting(ReaderKey::BothFeminine, locks);
                let now = Instant::now();
                assert_eq!(keys.follow(key(CAPS_LOCK, false, state), now), None);
                assert_eq!(keys.follow(key(CAPS_LOCK, true, state), now), None);
                assert_eq!(keys.compare(same), None);
                assert_eq!(keys.compare(other), Some(other == KeyboardLockState::On));
            }
        }
    }
}
