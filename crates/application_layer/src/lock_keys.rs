//! Whether Caps Lock or Num Lock has just changed, because nothing else tells it without seeing.
//!
//! The key brings the state of before, so the new one is known at once. When Caps Lock is the key of
//! the reader, only a double press changes it, and what the lights say after it is what counts.

use std::time::{Duration, Instant};

use domain::{KeyEvent, KeyboardLockState, KeyboardLocks, LockKey, ReaderKey};

/// The symbols of the keys and the bit of each one in the state of a key.
const CAPS_LOCK: (u32, u32) = (0xFFE5, 0x2);
const NUM_LOCK: (u32, u32) = (0xFF7F, 0x10);
/// Presses closer than this without a release are the same one, repeated by the keyboard.
const REPETITION: Duration = Duration::from_secs(1);
/// What the desktop takes to change the lights after the key.
const LIGHTS: Duration = Duration::from_millis(120);
/// A press this close to the release before it may be the second one, which changes the lock.
const SECOND_PRESS: Duration = Duration::from_millis(600);
/// How long the lights of a slow desktop are looked at again after a second press.
const LATE_LIGHTS: Duration = Duration::from_millis(720);

/// What is remembered of the two keys.
#[derive(Debug, Default)]
pub struct LockKeys {
    caps_is_reader: bool,
    /// The last press of each key that has not been released.
    held: [Option<Instant>; 2],
    /// When to look at the lights, and what they said before.
    look_at: Option<Instant>,
    /// Until when they may still change.
    look_until: Option<Instant>,
    released: Option<Instant>,
    is_second: bool,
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
    /// Starts with the key of the reader and with what the lights say.
    #[must_use]
    pub fn starting(reader_key: ReaderKey, now: KeyboardLocks) -> Self {
        Self {
            caps_is_reader: reader_key != ReaderKey::Insert,
            caps_before: now.caps_lock,
            ..Self::default()
        }
    }

    /// Follows a key, and tells which lock it changes and whether it is on from now.
    pub fn follow(&mut self, key: KeyEvent, now: Instant) -> Option<(LockKey, bool)> {
        let (lock, bit) = lock_of(key.symbol)?;
        let held = &mut self.held[usize::from(lock == LockKey::Num)];
        if key.released_resource {
            *held = None;
            if self.caps_is_reader && lock == LockKey::Caps {
                self.look_at = Some(now + LIGHTS);
                self.look_until = self.is_second.then(|| now + LATE_LIGHTS);
                self.released = Some(now);
            }
            return None;
        }
        let last = held.replace(now);
        let repeated = last.is_some_and(|last| now.duration_since(last) < REPETITION);
        let of_reader = self.caps_is_reader && lock == LockKey::Caps;
        if of_reader && !repeated {
            self.is_second = self
                .released
                .is_some_and(|released| now.duration_since(released) < SECOND_PRESS);
            self.meet_caps(key.current_status & bit != 0);
        }
        (!repeated && !of_reader).then_some((lock, key.current_status & bit == 0))
    }

    // A state that nobody knew is not a change when it becomes known, so the key tells it first. Nor is
    // one that came too late to be told: said now, it would cut the answer of this key.
    const fn meet_caps(&mut self, is_on: bool) {
        let is_unknown = matches!(
            self.caps_before,
            KeyboardLockState::Unknown | KeyboardLockState::Conflicting
        );
        if is_unknown || self.look_at.is_none() {
            self.caps_before = if is_on {
                KeyboardLockState::On
            } else {
                KeyboardLockState::Off
            };
        }
    }

    /// Whether Caps Lock is on, if the lights say something else than before. After a second press they
    /// are looked at again for a while, because some desktops change them late.
    pub fn compare(&mut self, lights: KeyboardLockState, now: Instant) -> Option<bool> {
        let on = match lights {
            KeyboardLockState::On => Some(true),
            KeyboardLockState::Off => Some(false),
            KeyboardLockState::Unknown | KeyboardLockState::Conflicting => None,
        };
        let changed = on.filter(|_| lights != self.caps_before);
        if changed.is_none() {
            let again = now + LIGHTS;
            self.look_at = self.look_at.or_else(|| {
                self.look_until
                    .is_some_and(|end| again <= end)
                    .then_some(again)
            });
            return None;
        }
        self.caps_before = lights;
        self.look_until = None;
        changed
    }

    /// When the lights have to be looked at.
    #[must_use]
    pub const fn deadline(&self) -> Option<Instant> {
        self.look_at
    }

    /// Tells once that the desktop has had time to change the lights.
    pub fn take_due(&mut self, now: Instant) -> bool {
        self.look_at.take_if(|due| *due <= now).is_some()
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // A key as the desktop gives it, with the state of before.
    fn key((symbol, _): (u32, u32), released: bool, state: u32) -> KeyEvent {
        KeyEvent {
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
        assert!(!keys.take_due(now));
        assert!(keys.take_due(now + LIGHTS));
        assert!(!keys.take_due(now + LIGHTS));
        assert_eq!(keys.compare(KeyboardLockState::Off, now), None);
        assert_eq!(keys.deadline(), None);
        assert_eq!(keys.compare(KeyboardLockState::On, now), Some(true));
        assert_eq!(keys.compare(KeyboardLockState::Unknown, now), None);
        assert_eq!(keys.compare(KeyboardLockState::On, now), None);
        assert_eq!(keys.compare(KeyboardLockState::Off, now), Some(false));
        let num = keys.follow(key(NUM_LOCK, false, 0), now);
        assert_eq!(num, Some((LockKey::Num, true)));
    }

    // A desktop that changes the lights late is still heard, without another key.
    #[test]
    fn late_lights_are_told_once() {
        let off = KeyboardLocks {
            caps_lock: KeyboardLockState::Off,
            ..KeyboardLocks::default()
        };
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let double_press = |keys: &mut LockKeys| {
            for (released, ms) in [(false, 0), (true, 50), (false, 150), (true, 200)] {
                assert_eq!(keys.follow(key(CAPS_LOCK, released, 0), after(ms)), None);
            }
        };
        let mut keys = LockKeys::starting(ReaderKey::BothFeminine, off);
        double_press(&mut keys);
        assert!(keys.take_due(after(320)));
        assert_eq!(keys.compare(KeyboardLockState::Unknown, after(320)), None);
        assert!(keys.take_due(after(440)));
        assert_eq!(keys.compare(KeyboardLockState::On, after(440)), Some(true));
        assert_eq!(keys.deadline(), None);
        // lights that never change are left, and one that came too late does not cut the next answer
        let mut keys = LockKeys::starting(ReaderKey::BothFeminine, off);
        double_press(&mut keys);
        let mut looks = 0;
        while let Some(due) = keys.deadline() {
            assert!(keys.take_due(due));
            assert_eq!(keys.compare(KeyboardLockState::Off, due), None);
            looks += 1;
        }
        assert_eq!(looks, 6);
        let on = CAPS_LOCK.1;
        assert_eq!(keys.follow(key(CAPS_LOCK, false, on), after(5_000)), None);
        assert_eq!(keys.follow(key(CAPS_LOCK, true, on), after(5_100)), None);
        assert_eq!(keys.compare(KeyboardLockState::On, after(5_220)), None);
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
                assert_eq!(keys.compare(same, now), None);
                assert_eq!(
                    keys.compare(other, now),
                    Some(other == KeyboardLockState::On)
                );
            }
        }
    }
}
