//! Turns the raw events of one keyboard into balanced presses and releases.

use std::time::Duration;

use ffi_linux::EventInputRaw;

const SYNCHRONIZATION: u16 = 0;
const REPORT: u16 = 0;
const DROPPED: u16 = 3;
const KEY: u16 = 1;
const RELATIVE: u16 = 2;
const VERTICAL_WHEEL: u16 = 8;
const HORIZONTAL_WHEEL: u16 = 6;
const RELEASED: i32 = 0;
const PRESSED: i32 = 1;
const REPEATED: i32 = 2;

/// One press or release, with the kernel's code and monotonic time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyChange {
    pub code: u16,
    pub pressed: bool,
    /// The key was already down.
    pub repeated: bool,
    pub time: Duration,
}

/// What an event means for its keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Meaning {
    Change(KeyChange),
    /// A wheel of the keyboard moved.
    Turn {
        wheel: u16,
        amount: i32,
    },
    /// The kernel lost events until here, so some of the held keys may be up by now.
    Lost,
    Nothing,
}

/// The keys that one keyboard holds now.
#[derive(Debug, Default)]
pub(super) struct HeldKeys {
    codes: Vec<u16>,
    /// What comes until the next report belongs to one that lost its beginning.
    is_dropping: bool,
}

impl HeldKeys {
    /// Reserves more keys than two hands hold.
    pub(super) fn new() -> Self {
        Self {
            codes: Vec::with_capacity(32),
            is_dropping: false,
        }
    }

    /// Follows the reports of the keyboard, and says when one ends a loss.
    fn synchronize(&mut self, code: u16) -> Meaning {
        let was_dropping = self.is_dropping;
        self.is_dropping = code == DROPPED || was_dropping && code != REPORT;
        if was_dropping && !self.is_dropping {
            return Meaning::Lost;
        }
        Meaning::Nothing
    }

    /// Interprets an event of a key.
    pub(super) fn apply(&mut self, event: EventInputRaw) -> Meaning {
        if event.value_type == SYNCHRONIZATION {
            return self.synchronize(event.source_code);
        }
        if self.is_dropping {
            return Meaning::Nothing;
        }
        let code = event.source_code;
        if event.value_type == RELATIVE && matches!(code, VERTICAL_WHEEL | HORIZONTAL_WHEEL) {
            let amount = event.value;
            return Meaning::Turn {
                wheel: code,
                amount,
            };
        }
        if event.value_type != KEY {
            return Meaning::Nothing;
        }
        let position = self.codes.iter().position(|held| *held == code);
        let change = KeyChange {
            code,
            pressed: event.value != RELEASED,
            repeated: event.value == REPEATED,
            time: time(event),
        };
        match (position, event.value) {
            (None, PRESSED) => self.codes.push(code),
            (Some(index), RELEASED) => {
                self.codes.swap_remove(index);
            }
            (Some(_), REPEATED) => {}
            _ => return Meaning::Nothing,
        }
        Meaning::Change(change)
    }

    /// Notes a key that went down before anyone followed this keyboard, and gives its press.
    pub(super) fn hold(&mut self, code: u16, time: Duration) -> KeyChange {
        if !self.has(code) {
            self.codes.push(code);
        }
        KeyChange {
            pressed: true,
            time,
            ..release_of(code)
        }
    }

    /// Whether this keyboard holds a key.
    pub(super) fn has(&self, code: u16) -> bool {
        self.codes.contains(&code)
    }

    /// The keys that are down, unless something was lost.
    pub(super) fn into_codes(self) -> Option<Vec<u16>> {
        (!self.is_dropping).then_some(self.codes)
    }

    /// Releases the keys that went up in a loss. What came right after it knows better than the keyboard,
    /// which only tells how it is now: a press says that the key was up, and a release that it was down.
    pub(super) fn release_absent(
        &mut self,
        is_down: impl Fn(u16) -> bool,
        later: &[EventInputRaw],
    ) -> Vec<KeyChange> {
        let went_up = |code: u16| first_move(later, code).unwrap_or_else(|| !is_down(code));
        let absent = self.codes.extract_if(.., |code| went_up(*code));
        absent.map(release_of).collect()
    }

    /// Releases everything, for a keyboard that will send no more events.
    pub(super) fn release_all(&mut self) -> impl Iterator<Item = KeyChange> + use<> {
        std::mem::take(&mut self.codes).into_iter().map(release_of)
    }
}

/// The release of a key that never came.
const fn release_of(code: u16) -> KeyChange {
    KeyChange {
        code,
        pressed: false,
        repeated: false,
        time: Duration::ZERO,
    }
}

/// Whether an event starts a press, without changing anything.
pub(super) const fn is_press(event: EventInputRaw) -> bool {
    event.value_type == KEY && event.value == PRESSED
}

/// Whether an event is the release of a key.
pub(super) const fn is_release(event: EventInputRaw, code: u16) -> bool {
    event.value_type == KEY && event.value == RELEASED && event.source_code == code
}

/// Whether the first move of a key is a press. Another loss may hide one, so nothing after it counts.
pub(super) fn first_move(events: &[EventInputRaw], code: u16) -> Option<bool> {
    let is_loss = |event: &&EventInputRaw| {
        event.value_type == SYNCHRONIZATION && event.source_code == DROPPED
    };
    let known = events.iter().take_while(|event| !is_loss(event));
    let mut moves = known.filter(|event| event.value_type == KEY && event.source_code == code);
    let first = moves.find(|event| matches!(event.value, PRESSED | RELEASED));
    first.map(|event| event.value == PRESSED)
}

/// The last keys and turns of a keyboard in their order, so that a chord stays a chord, and whether the
/// reader knows each one. Nothing is left down, because the releases that are missing will come
/// from the physical keyboard.
pub(super) fn last_changes(mut held: HeldKeys, events: &[EventInputRaw]) -> Vec<(Meaning, bool)> {
    let mut untold = Vec::new();
    let mut changes = Vec::new();
    for event in events {
        let meaning = held.apply(*event);
        let Meaning::Change(change) = meaning else {
            if matches!(meaning, Meaning::Turn { .. }) {
                changes.push((meaning, false));
            }
            continue;
        };
        if change.repeated {
            continue;
        }
        let position = untold.iter().position(|code| *code == change.code);
        if change.pressed {
            untold.push(change.code);
        } else if let Some(position) = position {
            untold.swap_remove(position);
        }
        changes.push((meaning, !change.pressed && position.is_none()));
    }
    let releases = held.release_all();
    let is_known = |change: KeyChange| !untold.contains(&change.code);
    changes.extend(releases.map(|change| (Meaning::Change(change), is_known(change))));
    changes
}

/// The keys and turns of a keyboard that could not be kept, in their order. The applications saw the owed ones go down,
/// so they are down from the beginning and go up where they really did, and a chord stays a chord.
pub(super) fn changes_to_pay(owed: &[u16], events: &[EventInputRaw]) -> Vec<Meaning> {
    let mut held = HeldKeys::new();
    let mut changes = Vec::new();
    for code in owed {
        changes.push(Meaning::Change(held.hold(*code, Duration::ZERO)));
    }
    let later = last_changes(held, events).into_iter();
    changes.extend(later.map(|(meaning, _)| meaning));
    changes
}

/// The time of an event; a negative one never comes from the monotonic clock.
pub(super) fn time(event: EventInputRaw) -> Duration {
    let seconds = u64::try_from(event.seconds).unwrap_or(0);
    let microseconds = u64::try_from(event.microseconds).unwrap_or(0);
    Duration::from_secs(seconds) + Duration::from_micros(microseconds)
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn event(value_type: u16, source_code: u16, value: i32) -> EventInputRaw {
        EventInputRaw {
            seconds: 2,
            microseconds: 500_000,
            value_type,
            source_code,
            value,
        }
    }

    fn change(code: u16, pressed: bool) -> Meaning {
        Meaning::Change(KeyChange {
            code,
            pressed,
            repeated: false,
            time: Duration::from_millis(2_500),
        })
    }

    // The key of a change, and whether it goes down.
    fn key_of(meaning: &Meaning) -> (u16, bool) {
        match meaning {
            Meaning::Change(change) => (change.code, change.pressed),
            other => panic!("{other:?} is not a key"),
        }
    }

    // The wheel turned while only this process had the keyboard, between two keys.
    #[test]
    fn a_wheel_turns_in_its_place_when_the_keyboard_is_let_go() {
        let events = [
            event(KEY, 30, 1),
            event(KEY, 30, 0),
            event(RELATIVE, 8, 1),
            event(RELATIVE, 6, -1),
            event(KEY, 31, 1),
            event(KEY, 31, 0),
        ];
        let turn = |wheel, amount| Meaning::Turn { wheel, amount };
        let expected = [turn(8, 1), turn(6, -1)];
        assert_eq!(changes_to_pay(&[], &events)[2..4], expected);
        let last = last_changes(HeldKeys::new(), &events);
        assert_eq!(last.len(), events.len());
        assert_eq!(last[2..4], expected.map(|turn| (turn, false)));
    }

    #[test]
    fn presses_and_releases_are_balanced_and_repetitions_are_marked() {
        let mut held = HeldKeys::new();
        // This key was already down before the capture.
        assert_eq!(held.apply(event(KEY, 28, 0)), Meaning::Nothing);
        assert_eq!(held.apply(event(KEY, 30, 1)), change(30, true));
        assert_eq!(held.apply(event(KEY, 30, 1)), Meaning::Nothing);
        assert_eq!(held.apply(event(KEY, 28, 2)), Meaning::Nothing);
        let Meaning::Change(repeated) = held.apply(event(KEY, 30, 2)) else {
            panic!("a held key repeats");
        };
        assert!(repeated.pressed && repeated.repeated);
        assert_eq!(held.apply(event(KEY, 30, 0)), change(30, false));
        assert_eq!(held.apply(event(KEY, 30, 0)), Meaning::Nothing);
    }

    // Ctrl went down for the applications too, and it is still down for the letter.
    #[test]
    fn a_key_of_before_goes_up_in_its_place() {
        let mut held = HeldKeys::new();
        let press = held.hold(29, Duration::from_millis(1));
        assert!(press.pressed && !press.repeated && held.has(29));
        let events = [event(KEY, 46, 1), event(KEY, 46, 0), event(KEY, 29, 0)];
        let changes = events.map(|event| held.apply(event));
        let expected = [change(46, true), change(46, false), change(29, false)];
        assert_eq!(changes, expected);
    }

    // Ctrl+C is still Ctrl+C for the terminal that is visible now.
    #[test]
    fn a_chord_that_was_read_late_stays_a_chord() {
        let read = |events: &[(u16, i32)]| {
            let events: Vec<_> = events
                .iter()
                .map(|&(code, value)| event(KEY, code, value))
                .collect();
            last_changes(HeldKeys::new(), &events)
                .iter()
                .map(|(meaning, _)| key_of(meaning))
                .collect::<Vec<_>>()
        };
        let chord = [(29, true), (46, true), (46, false), (29, false)];
        assert_eq!(read(&[(29, 1), (46, 1), (46, 2), (46, 0), (29, 0)]), chord);
        assert_eq!(read(&[(29, 1), (46, 1)])[..2], chord[..2]);
        assert_eq!(read(&[(29, 1), (46, 1)]).len(), 4);
        // a key that was down before is released where it was pressed
        assert_eq!(
            read(&[(56, 0), (30, 1), (30, 0)]),
            [(30, true), (30, false)]
        );
    }

    // Ctrl and Shift went down for everybody, and the letter and the release of Ctrl only came here. Shift is
    // still down, and its own keyboard will release it.
    #[test]
    fn a_keyboard_that_is_given_back_pays_the_whole_chord() {
        let events = [event(KEY, 46, 1), event(KEY, 46, 0), event(KEY, 29, 0)];
        let changes_to_pay = |owed: &[u16], events: &[EventInputRaw]| {
            let paid = changes_to_pay(owed, events);
            paid.iter().map(key_of).collect::<Vec<_>>()
        };
        let paid = changes_to_pay(&[29], &events);
        assert_eq!(paid, [(29, true), (46, true), (46, false), (29, false)]);
        // without its release in the events the key does not stay down
        assert_eq!(changes_to_pay(&[29], &[]), [(29, true), (29, false)]);
        let tap = [event(KEY, 30, 1), event(KEY, 30, 0)];
        assert_eq!(changes_to_pay(&[], &tap), [(30, true), (30, false)]);
    }

    // The letter of a chord goes before the release of its Ctrl, and the reader does not know it.
    #[test]
    fn the_reader_only_hears_of_the_keys_that_it_knew() {
        let mut held = HeldKeys::new();
        for code in [29, 56] {
            held.apply(event(KEY, code, 1));
        }
        let queued = [event(KEY, 46, 1), event(KEY, 46, 0), event(KEY, 29, 0)];
        let told: Vec<_> = last_changes(held, &queued)
            .iter()
            .map(|(meaning, is_known)| {
                let (code, pressed) = key_of(meaning);
                (code, pressed, *is_known)
            })
            .collect();
        assert_eq!(
            told,
            [
                (46, true, false),
                (46, false, false),
                (29, false, true),
                (56, false, true)
            ]
        );
    }

    #[test]
    fn a_lost_keyboard_releases_what_it_held() {
        let mut held = HeldKeys::new();
        held.apply(event(KEY, 30, 1));
        held.apply(event(KEY, 42, 1));
        let released: Vec<_> = held
            .release_all()
            .map(|change| (change.code, change.pressed))
            .collect();
        assert_eq!(released, [(30, false), (42, false)]);
        assert_eq!(held.release_all().count(), 0);
    }

    // A loss ends with its report, and the tap that comes after it is whole.
    #[test]
    fn a_loss_only_takes_the_events_of_its_report() {
        let mut held = HeldKeys::new();
        for code in [42, 30] {
            held.apply(event(KEY, code, 1));
        }
        let lost = [
            event(SYNCHRONIZATION, DROPPED, 0),
            event(KEY, 48, 1),
            event(SYNCHRONIZATION, REPORT, 0),
        ];
        let meanings = lost.map(|event| held.apply(event));
        assert_eq!(
            meanings,
            [Meaning::Nothing, Meaning::Nothing, Meaning::Lost]
        );
        // the letter went up meanwhile, and Shift is still down
        let released = held.release_absent(|code| code == 42, &[]);
        assert_eq!(released, [release_of(30)]);
        assert!(held.has(42) && !held.has(30) && !held.has(48));
        assert_eq!(held.apply(event(KEY, 20, 1)), change(20, true));
        let report = event(SYNCHRONIZATION, REPORT, 0);
        assert_eq!(held.apply(report), Meaning::Nothing);
        assert_eq!(held.apply(event(KEY, 20, 0)), change(20, false));
    }

    // After a loss, a key that goes up later is still down for the letters before.
    #[test]
    fn a_chord_after_a_loss_is_still_a_chord() {
        let mut held = HeldKeys::new();
        for code in [29, 56] {
            held.apply(event(KEY, code, 1));
        }
        let later = [event(KEY, 46, 1), event(KEY, 46, 0), event(KEY, 29, 0)];
        let released = held.release_absent(|_| false, &later);
        assert_eq!(released, [release_of(56)]);
        let changes = later.map(|event| held.apply(event));
        assert_eq!(
            changes,
            [change(46, true), change(46, false), change(29, false)]
        );
    }

    // Ctrl went up in the loss and down again after the letter, so the keyboard says that it is down. Its
    // first move is a press, which tells that the letter was alone.
    #[test]
    fn a_press_after_a_loss_ends_the_one_of_before() {
        let mut held = HeldKeys::new();
        held.apply(event(KEY, 29, 1));
        let later = [event(KEY, 46, 1), event(KEY, 46, 0), event(KEY, 29, 1)];
        assert_eq!(
            held.release_absent(|code| code == 29, &later),
            [release_of(29)]
        );
        let changes = later.map(|event| held.apply(event));
        let expected = [change(46, true), change(46, false), change(29, true)];
        assert_eq!(changes, expected);
        // a repetition says nothing, and neither does what comes after another loss
        let unsure = [
            event(KEY, 29, 2),
            event(SYNCHRONIZATION, DROPPED, 0),
            event(KEY, 29, 1),
        ];
        assert_eq!(held.release_absent(|_| true, &unsure), []);
    }

    // The fine steps of a wheel come with its whole ones, which the desktop needs alone.
    #[test]
    fn the_wheels_of_a_keyboard_turn() {
        let mut held = HeldKeys::new();
        for (wheel, amount) in [(8, 1), (6, -2)] {
            let turned = held.apply(event(RELATIVE, wheel, amount));
            assert_eq!(turned, Meaning::Turn { wheel, amount });
        }
        for other in [0, 1, 11, 12] {
            assert_eq!(held.apply(event(RELATIVE, other, 1)), Meaning::Nothing);
        }
    }

    #[test]
    fn other_events_mean_nothing() {
        let mut held = HeldKeys::new();
        assert!(is_press(event(KEY, 30, 1)) && !is_press(event(KEY, 30, 2)));
        for (value_type, code) in [(SYNCHRONIZATION, 0), (4, 4), (17, 1)] {
            assert_eq!(held.apply(event(value_type, code, 1)), Meaning::Nothing);
        }
    }
}
