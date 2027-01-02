//! Decides which keys the screen reader takes, with the rules of the compositors.

use std::time::Duration;

use crate::reader_grabs::KEYPAD_INSERT;

// More keys held at once than ten fingers can press.
const HELD_KEYS: usize = 32;
// The kernel repeats after 250 ms, too soon for a slow finger. The compositors wait this long.
const REPETITION_DELAY: Duration = Duration::from_millis(500);
/// Entries that one client may ask for in each list.
pub(super) const GRAB_LIMIT: usize = 512;

/// One physical press or release, already translated with the active layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Key {
    pub(super) code: u16,
    pub(super) symbol: u32,
    pub(super) state: u32,
    pub(super) pressed: bool,
    pub(super) time: Duration,
}

/// Who receives a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Verdict {
    /// The screen reader receives a `KeyEvent`.
    pub(super) notified: bool,
    /// The application does not see it.
    pub(super) taken: bool,
    /// The layout state does not move, so a taken Caps Lock does not lock.
    pub(super) ignored: bool,
}

/// What the screen reader asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Request {
    pub(super) watch: bool,
    pub(super) everything: bool,
    pub(super) modifiers: Vec<u32>,
    pub(super) keystrokes: Vec<(u32, u32)>,
}

/// A taken key that is still down.
#[derive(Clone, Copy, Debug)]
struct Held {
    code: u16,
    symbol: u32,
    since: Duration,
    /// The reader that took it is not the one of now, which knows nothing of the key.
    is_foreign: bool,
}

/// The request in force and the keys that it already took.
#[derive(Debug, Default)]
pub(super) struct KeyGrabs {
    pub(super) request: Request,
    held: Vec<Held>,
    tap: DoubleTap,
}

impl KeyGrabs {
    /// Reserves everything that a key may need.
    pub(super) fn new() -> Self {
        Self {
            request: Request::default(),
            held: Vec::with_capacity(HELD_KEYS),
            tap: DoubleTap::default(),
        }
    }

    /// Forgets what the previous reader asked for. Its keys only wait to be released.
    pub(super) fn follow_new_reader(&mut self) {
        self.request = Request::default();
        for held in &mut self.held {
            held.is_foreign = true;
        }
        self.tap.forget_reader();
    }

    /// Classifies a key; `delay` is the time allowed for the second tap.
    pub(super) fn classify(&mut self, key: Key, delay: Duration) -> Verdict {
        // while everything is taken, no second tap goes to the application
        let modifier = !self.request.everything && self.request.modifiers.contains(&key.symbol);
        let ignored = self.tap.first_tap(key, modifier, delay);
        let wanted = self.wants(key);
        let (taken, is_known) = if modifier && !ignored {
            (false, false)
        } else if key.pressed {
            let taken = wanted && self.hold(key);
            (taken, taken)
        } else {
            let released = self.release(key.code);
            (
                released.is_some(),
                released.is_some_and(|held| !held.is_foreign),
            )
        };
        Verdict {
            notified: wanted || is_known || self.request.watch,
            taken,
            // what the application sees moves its layout, so it also moves this one
            ignored: ignored && taken,
        }
    }

    /// Whether the request covers this key now.
    fn wants(&self, key: Key) -> bool {
        let request = &self.request;
        request.everything
            || request.modifiers.contains(&key.symbol)
            || self.tap.follows_second_tap()
            || self
                .held
                .iter()
                .any(|held| !held.is_foreign && request.modifiers.contains(&held.symbol))
            || request.keystrokes.contains(&(key.symbol, key.state))
    }

    /// Remembers a taken key; without room the application receives it.
    fn hold(&mut self, key: Key) -> bool {
        if self.held.len() == HELD_KEYS {
            return false;
        }
        self.held.push(Held {
            code: key.code,
            symbol: key.symbol,
            since: key.time,
            is_foreign: false,
        });
        true
    }

    /// Whether a held key repeats for the reader: not its own keys, and not at the first moment.
    pub(super) fn repeats(&self, key: Key) -> bool {
        self.held.iter().any(|held| {
            held.code == key.code
                && !held.is_foreign
                && held.symbol != KEYPAD_INSERT
                && !self.request.modifiers.contains(&held.symbol)
                && key.time.saturating_sub(held.since) >= REPETITION_DELAY
        })
    }

    /// A release goes wherever its press went, even if the symbol changed.
    fn release(&mut self, code: u16) -> Option<Held> {
        let position = self.held.iter().position(|held| held.code == code)?;
        Some(self.held.swap_remove(position))
    }
}

/// A second tap that is still down in the application.
#[derive(Clone, Copy, Debug)]
struct PassedKey {
    code: u16,
    /// The reader of now knows that it is down, so what follows it is an order.
    is_followed: bool,
}

/// Lets the second quick tap of a reader key reach the application.
#[derive(Debug, Default)]
struct DoubleTap {
    last: Option<(u32, Duration)>,
    released_once: bool,
    /// One place for each finger that could hold one.
    passed: [Option<PassedKey>; 10],
}

impl DoubleTap {
    /// Whether this is a reader key that the application must not see.
    fn first_tap(&mut self, key: Key, modifier: bool, delay: Duration) -> bool {
        let quick = self.last.is_some_and(|(symbol, time)| {
            symbol == key.symbol && key.time.saturating_sub(time) < delay
        });
        self.last = Some((key.symbol, key.time));
        let mut passed = self.passed.iter_mut();
        if !key.pressed
            && let Some(slot) = passed.find(|slot| slot.is_some_and(|it| it.code == key.code))
        {
            *slot = None;
            return false;
        }
        if !modifier {
            self.released_once = false;
            return false;
        }
        let second = quick && key.pressed && self.released_once;
        self.released_once = quick && !key.pressed;
        // without a place for it the reader keeps the key
        let place = self.passed.iter_mut().find(|slot| slot.is_none());
        let Some(slot) = place.filter(|_| second) else {
            return true;
        };
        *slot = Some(PassedKey {
            code: key.code,
            is_followed: true,
        });
        false
    }

    /// Another reader knows nothing of these taps, and their releases still go to the application.
    fn forget_reader(&mut self) {
        self.last = None;
        self.released_once = false;
        for passed in self.passed.iter_mut().flatten() {
            passed.is_followed = false;
        }
    }

    /// Whether some second tap is still down for this reader. The application has that press, but
    /// not the letters of the order.
    fn follows_second_tap(&self) -> bool {
        self.passed
            .iter()
            .flatten()
            .any(|passed| passed.is_followed)
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    const INSERT: u32 = 0xFF63;
    const CAPS: u32 = 0xFFE5;
    const DELAY: Duration = Duration::from_millis(500);

    fn key(code: u16, symbol: u32, pressed: bool, millis: u64) -> Key {
        Key {
            code,
            symbol,
            state: 0,
            pressed,
            time: Duration::from_millis(millis),
        }
    }

    fn reader() -> KeyGrabs {
        let mut grabs = KeyGrabs::new();
        grabs.request.modifiers = vec![INSERT, CAPS];
        grabs.request.watch = true;
        grabs
    }

    #[test]
    fn a_key_under_the_reader_key_never_reaches_the_application() {
        let mut grabs = reader();
        assert!(grabs.classify(key(110, INSERT, true, 0), DELAY).taken);
        assert!(grabs.classify(key(30, 97, true, 10), DELAY).taken);
        // The reader key goes up first: the release still belongs to the reader.
        assert!(grabs.classify(key(110, INSERT, false, 20), DELAY).taken);
        assert!(grabs.classify(key(30, 65, false, 30), DELAY).taken);
        let next = grabs.classify(key(30, 97, true, 40), DELAY);
        assert!(next.notified && !next.taken && !next.ignored);
    }

    // The key that the previous reader held is no key of the next one, which never knew of it.
    #[test]
    fn a_new_reader_does_not_inherit_the_keys_that_are_down() {
        let mut grabs = reader();
        assert!(grabs.classify(key(110, INSERT, true, 0), DELAY).taken);
        assert!(grabs.classify(key(31, 115, true, 5), DELAY).taken);
        assert!(grabs.repeats(key(31, 115, true, 900)));
        grabs.follow_new_reader();
        grabs.request.modifiers = vec![INSERT];
        assert!(!grabs.repeats(key(31, 115, true, 900)));
        let letter = grabs.classify(key(30, 97, true, 910), DELAY);
        assert!(!letter.taken && !letter.notified);
        let release = grabs.classify(key(110, INSERT, false, 920), DELAY);
        assert!(release.taken);
        assert!(grabs.classify(key(110, INSERT, true, 2_000), DELAY).taken);
        assert!(grabs.classify(key(30, 97, true, 2_010), DELAY).taken);
    }

    #[test]
    fn a_key_pressed_before_the_reader_key_is_released_to_the_application() {
        let mut grabs = reader();
        assert!(!grabs.classify(key(42, 0xFFE1, true, 0), DELAY).taken);
        assert!(grabs.classify(key(110, INSERT, true, 10), DELAY).taken);
        assert!(!grabs.classify(key(42, 0xFFE1, false, 20), DELAY).taken);
    }

    #[test]
    fn only_a_quick_second_tap_reaches_the_application() {
        let taps = |second: u64| {
            let mut grabs = reader();
            [(true, 0), (false, 80), (true, second), (false, second + 80)]
                .map(|(pressed, time)| grabs.classify(key(58, CAPS, pressed, time), DELAY))
                .map(|verdict| (verdict.taken, verdict.ignored))
        };
        assert_eq!(
            taps(200),
            [(true, true), (true, true), (false, false), (false, false)]
        );
        assert_eq!(taps(900), [(true, true); 4]);
    }

    // The application had the press, so the release moves the layout although the reader wants the key now.
    #[test]
    fn a_key_that_becomes_of_the_reader_while_down_is_released_whole() {
        let mut grabs = reader();
        grabs.request.modifiers = vec![INSERT];
        let press = grabs.classify(key(58, CAPS, true, 0), DELAY);
        grabs.request.modifiers = vec![CAPS];
        let release = grabs.classify(key(58, CAPS, false, 50), DELAY);
        for verdict in [press, release] {
            assert!(!verdict.taken && !verdict.ignored);
        }
        // the next press is already of the reader, and locks nothing
        let next = grabs.classify(key(58, CAPS, true, 2_000), DELAY);
        assert!(next.taken && next.ignored);
    }

    // The letter of an order that follows the second tap is only of the reader.
    #[test]
    fn a_letter_after_the_second_tap_has_only_one_destination() {
        let mut grabs = reader();
        for (pressed, time) in [(true, 0), (false, 80), (true, 200)] {
            grabs.classify(key(110, INSERT, pressed, time), DELAY);
        }
        for (pressed, time) in [(true, 210), (false, 230)] {
            let letter = grabs.classify(key(20, 116, pressed, time), DELAY);
            assert!(letter.taken && letter.notified);
        }
        // the application gets the release of the press that it had, and then its letters
        assert!(!grabs.classify(key(110, INSERT, false, 300), DELAY).taken);
        assert!(!grabs.classify(key(20, 116, true, 310), DELAY).taken);
    }

    // Two reader keys are down after their second taps, and the release of one does not free the letters.
    #[test]
    fn two_second_taps_are_followed_until_the_last_one() {
        let mut grabs = reader();
        for (code, symbol, start) in [(110, INSERT, 0), (58, CAPS, 120)] {
            for (pressed, later) in [(true, 0), (false, 40), (true, 80)] {
                grabs.classify(key(code, symbol, pressed, start + later), DELAY);
            }
        }
        assert!(!grabs.classify(key(58, CAPS, false, 240), DELAY).taken);
        for (pressed, time) in [(true, 280), (false, 300)] {
            assert!(grabs.classify(key(20, 116, pressed, time), DELAY).taken);
        }
        assert!(!grabs.classify(key(110, INSERT, false, 320), DELAY).taken);
        assert!(!grabs.classify(key(20, 116, true, 340), DELAY).taken);
    }

    // A reader that starts with that key down knows nothing of it.
    #[test]
    fn a_new_reader_does_not_follow_the_second_tap() {
        let mut grabs = reader();
        for (pressed, time) in [(true, 0), (false, 80), (true, 200)] {
            grabs.classify(key(110, INSERT, pressed, time), DELAY);
        }
        grabs.follow_new_reader();
        assert!(!grabs.classify(key(20, 116, true, 210), DELAY).taken);
        assert!(!grabs.classify(key(110, INSERT, false, 300), DELAY).taken);
    }

    // With everything taken, a double tap of the reader key is also of the reader.
    #[test]
    fn a_full_grab_has_no_second_tap() {
        let mut grabs = reader();
        let taps = [(true, 0), (false, 80), (true, 200), (false, 280)];
        assert!(grabs.classify(key(58, CAPS, true, 0), DELAY).taken);
        assert!(grabs.classify(key(58, CAPS, false, 80), DELAY).taken);
        // the second press went to the application, and so does its release
        assert!(!grabs.classify(key(58, CAPS, true, 200), DELAY).taken);
        grabs.request.everything = true;
        assert!(!grabs.classify(key(58, CAPS, false, 280), DELAY).taken);
        for (pressed, time) in taps {
            let verdict = grabs.classify(key(58, CAPS, pressed, 1_000 + time), DELAY);
            assert!(verdict.taken && verdict.notified && !verdict.ignored);
        }
        grabs.request.everything = false;
        assert!(grabs.classify(key(58, CAPS, true, 1_400), DELAY).taken);
    }

    #[test]
    fn keystrokes_need_their_exact_state() {
        let mut grabs = KeyGrabs::new();
        grabs.request.keystrokes = vec![(97, 0x4)];
        assert!(!grabs.classify(key(30, 97, true, 0), DELAY).notified);
        let with_control = Key {
            state: 0x4,
            ..key(30, 97, true, 10)
        };
        let verdict = grabs.classify(with_control, DELAY);
        assert!(verdict.taken && verdict.notified && !verdict.ignored);
    }

    #[test]
    fn a_full_grab_takes_everything_and_nothing_is_taken_without_request() {
        let mut grabs = KeyGrabs::new();
        let free = grabs.classify(key(30, 97, true, 0), DELAY);
        assert!(!free.taken && !free.notified);
        assert!(!grabs.classify(key(30, 97, false, 5), DELAY).taken);
        grabs.request.everything = true;
        assert!(grabs.classify(key(30, 97, true, 10), DELAY).taken);
        grabs.request = Request::default();
        assert!(grabs.classify(key(30, 97, false, 20), DELAY).taken);
    }

    #[test]
    fn without_room_the_application_receives_the_key() {
        let mut grabs = KeyGrabs::new();
        grabs.request.everything = true;
        for code in 1..=32 {
            assert!(grabs.classify(key(code, 97, true, 0), DELAY).taken);
        }
        assert!(!grabs.classify(key(40, 97, true, 0), DELAY).taken);
        assert!(!grabs.classify(key(40, 97, false, 0), DELAY).taken);
    }
}
