//! Tries one keyboard, and says whether this process can hold it.

use std::fs;
use std::io::{self, ErrorKind};
use std::os::fd::{AsFd, BorrowedFd};
use std::time::Duration;

use ffi_linux::{
    CapabilitiesInput, CaptureInput, DeviceInput, Errno, ErrorReadingInput, EventInputRaw,
    MAX_EVENTS_INPUT, StateKeysInput,
};

use super::LAST_READS;
use super::held::{HeldKeys, Meaning, first_move, is_release, time};

/// Buttons of mice, gamepads and tablets, without the spare ones of `BTN_MISC`.
const POINTER_BUTTONS: std::ops::Range<u16> = 0x110..0x160;

/// Result of trying one keyboard.
pub(super) enum Attempt {
    Captured(OwnInput, FirstKeys),
    /// It was let go, and the applications still have to receive these keys.
    GivenBack(FirstKeys),
    InUse,
    Unsuitable,
}

/// What only this process received while it was taking the keyboard.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct FirstKeys {
    pub(super) events: Vec<EventInputRaw>,
    /// The keys whose press went to the applications and whose release did not.
    pub(super) owed: Vec<u16>,
    /// When the applications received their last key.
    pub(super) time: Duration,
}

/// A captured keyboard, without the events that the applications also received.
pub(super) struct OwnInput {
    input: CaptureInput,
    /// Time of the last event that was not only for this process.
    shared: Duration,
}

impl OwnInput {
    /// Reads the events that nobody else has.
    pub(super) fn read_from(
        &mut self,
        batch: &mut [EventInputRaw],
    ) -> Result<usize, ErrorReadingInput> {
        loop {
            let length = self.input.read_from(batch)?;
            let own = keep_own(&mut batch[..length], self.shared);
            if own > 0 {
                return Ok(own);
            }
        }
    }

    /// Adds what the keyboard still has. It is captured, so nobody else received those keys.
    pub(super) fn read_the_rest(&mut self, events: &mut Vec<EventInputRaw>) {
        read_while(|batch| self.read_from(batch), events);
    }

    /// Lets the keyboard go and adds what only this process received until then. The witness has
    /// what the applications receive from then on.
    pub(super) fn close(mut self, witness: Option<DeviceInput>, events: &mut Vec<EventInputRaw>) {
        let Some(mut witness) = witness else {
            return self.read_the_rest(events);
        };
        let is_free = self.input.let_go().is_ok();
        let mut last = Vec::new();
        self.read_the_rest(&mut last);
        if is_free {
            drop_shared(&mut last, first_of(|batch| witness.read_from(batch)));
        }
        events.append(&mut last);
    }
}

/// Another opening of a keyboard, which receives the same as the applications.
pub(super) fn witness_of(index: u32) -> Option<DeviceInput> {
    let witness = DeviceInput::open_resource(index).ok()?;
    witness.set_clock_monotonic().ok()?;
    Some(witness)
}

/// Reads everything that waits in a keyboard. A signal in the middle does not end it.
fn read_while(
    mut read: impl FnMut(&mut [EventInputRaw]) -> Result<usize, ErrorReadingInput>,
    events: &mut Vec<EventInputRaw>,
) {
    let mut batch = [EventInputRaw::default(); MAX_EVENTS_INPUT];
    for _ in 0..LAST_READS {
        match read(&mut batch) {
            Ok(length) if length > 0 => events.extend_from_slice(&batch[..length]),
            Err(ErrorReadingInput::Platform(Errno::INTR)) => {}
            _ => return,
        }
    }
}

/// The first event that a witness has, if it has one. A keyboard that cannot tell counts as one that has
/// none: a key that is given twice is better than one that nobody gets.
fn first_of(
    mut read: impl FnMut(&mut [EventInputRaw]) -> Result<usize, ErrorReadingInput>,
) -> Option<EventInputRaw> {
    let mut batch = [EventInputRaw::default(); MAX_EVENTS_INPUT];
    for _ in 0..LAST_READS {
        match read(&mut batch) {
            Ok(length) => return batch[..length].first().copied(),
            Err(ErrorReadingInput::Platform(Errno::INTR)) => {}
            Err(_) => return None,
        }
    }
    None
}

/// Leaves out the events from the first one that the applications received.
fn drop_shared(events: &mut Vec<EventInputRaw>, first: Option<EventInputRaw>) {
    events.retain(|event| first.is_none_or(|first| time(*event) < time(first)));
}

impl AsFd for OwnInput {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.input.as_fd()
    }
}

/// Moves the events after a time to the beginning, and counts them.
fn keep_own(events: &mut [EventInputRaw], shared: Duration) -> usize {
    let first = events.iter().position(|event| time(*event) > shared);
    let first = first.unwrap_or(events.len());
    events.copy_within(first.., 0);
    events.len() - first
}

/// Tries one keyboard; a key that is down would stay down for its application.
pub(super) fn capture(index: u32, own_name: &str) -> Attempt {
    let device = match open_foreign(index, own_name) {
        Ok(Some(device)) => device,
        Ok(None) => return Attempt::Unsuitable,
        Err(_) => return Attempt::InUse,
    };
    if !is_suitable(device.capabilities()) || device.set_clock_monotonic().is_err() {
        return Attempt::Unsuitable;
    }
    let idle =
        |state: Result<StateKeysInput, Errno>| state.is_ok_and(|keys| !keys.there_is_pressed());
    // Another opening receives the same as the applications, so it tells what they already have. It
    // is emptied first, and a question to the captured one would take the keys that wait in it.
    let Some(mut witness) = witness_of(index) else {
        return Attempt::InUse;
    };
    if witness.synchronize_state_keys().is_err() || !idle(device.synchronize_state_keys()) {
        return Attempt::InUse;
    }
    let Ok(input) = device.capture_record() else {
        return Attempt::InUse;
    };
    let Some((shared, down)) = last_shared(|batch| witness.read_from(batch)) else {
        return Attempt::InUse;
    };
    let mut input = OwnInput { input, shared };
    if down.as_ref().is_some_and(Vec::is_empty) {
        return Attempt::Captured(input, FirstKeys::default());
    }
    let first_keys = |events, owed| FirstKeys {
        events,
        owed,
        time: shared,
    };
    let mut events = Vec::new();
    input.read_the_rest(&mut events);
    // one that stays down would never be released for its application
    if let Some(down) = down.as_ref().filter(|down| owed(down, &events) == **down) {
        return Attempt::Captured(input, first_keys(events, down.clone()));
    }
    input.close(Some(witness), &mut events);
    let owed = down.map_or_else(|| released_first(&events), |down| owed(&down, &events));
    Attempt::GivenBack(first_keys(events, owed))
}

/// The keys that the applications saw down and that go up in the events of this process.
fn owed(down: &[u16], events: &[EventInputRaw]) -> Vec<u16> {
    let goes_up = |code: &u16| events.iter().any(|event| is_release(*event, *code));
    down.iter().copied().filter(goes_up).collect()
}

/// The keys that go up without having gone down here, so the applications saw them go down.
fn released_first(events: &[EventInputRaw]) -> Vec<u16> {
    let mut codes = Vec::new();
    for event in events {
        let code = event.source_code;
        if is_release(*event, code)
            && !codes.contains(&code)
            && first_move(events, code) == Some(false)
        {
            codes.push(code);
        }
    }
    codes
}

/// Reads what the applications received until the capture, and tells the time of the last event and
/// the keys that are down in them. A loss may hide one, so then no key is told, and the time still is:
/// what came later is only here.
fn last_shared(
    mut read: impl FnMut(&mut [EventInputRaw]) -> Result<usize, ErrorReadingInput>,
) -> Option<(Duration, Option<Vec<u16>>)> {
    let mut batch = [EventInputRaw::default(); MAX_EVENTS_INPUT];
    let mut held = HeldKeys::new();
    let mut is_whole = true;
    let mut shared = Duration::ZERO;
    loop {
        match read(&mut batch) {
            Ok(length) => {
                for event in &batch[..length] {
                    shared = shared.max(time(*event));
                    is_whole &= held.apply(*event) != Meaning::Lost;
                }
            }
            Err(ErrorReadingInput::Platform(Errno::AGAIN)) => {
                return Some((shared, held.into_codes().filter(|_| is_whole)));
            }
            Err(ErrorReadingInput::Platform(Errno::INTR)) => {}
            Err(_) => return None,
        }
    }
}

/// Opens the keyboard of another program. Without one there is nothing to try, and an error is a
/// computer that had no room for it now.
fn open_foreign(index: u32, own_name: &str) -> io::Result<Option<DeviceInput>> {
    match is_foreign(index, own_name) {
        Ok(true) => {}
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
        _ => return Ok(None),
    }
    match DeviceInput::open_resource(index) {
        Ok(device) => Ok(Some(device)),
        // it is gone; a permission that was there may come back
        Err(Errno::NOENT | Errno::NODEV | Errno::NXIO) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Whether a device is certainly not the virtual keyboard of this process.
fn is_foreign(index: u32, own_name: &str) -> io::Result<bool> {
    let path = fs::read_link(format!("/sys/class/input/event{index}/device"))?;
    Ok(path.file_name().is_some_and(|name| name != own_name))
}

/// A device that is also a pointer would lose its movement, so it stays with the compositor.
///
/// Many wireless keyboards announce a volume control, a wheel and a spare button that they do
/// not have, and they are keyboards all the same.
fn is_suitable(capabilities: &CapabilitiesInput) -> bool {
    capabilities.is_keyboard()
        && !capabilities.moves_pointer()
        && !POINTER_BUTTONS
            .into_iter()
            .any(|code| capabilities.supports_key(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(microseconds: i64, code: u16, value: i32) -> EventInputRaw {
        EventInputRaw {
            seconds: 1,
            microseconds,
            value_type: 1,
            source_code: code,
            value,
        }
    }

    // Plays what the witness reads before it has nothing else.
    fn shared(events: &[EventInputRaw]) -> Option<(Duration, Option<Vec<u16>>)> {
        let mut batches = events.chunks(2);
        last_shared(|batch| {
            let next = batches.next().ok_or(Errno::AGAIN);
            let next = next.map_err(ErrorReadingInput::Platform)?;
            batch[..next.len()].copy_from_slice(next);
            Ok(next.len())
        })
    }

    // A tap that only this process received is kept, and one that the applications had is not.
    #[test]
    fn a_tap_during_the_capture_is_delivered_once() {
        assert_eq!(shared(&[]), Some((Duration::ZERO, Some(vec![]))));
        let before = [key(10, 30, 1), key(20, 30, 0)];
        let last = Duration::from_micros(1_000_020);
        assert_eq!(shared(&before), Some((last, Some(vec![]))));
        let after = [key(30, 31, 1), key(40, 31, 0)];
        let mut queued = [before, after].concat();
        assert_eq!(keep_own(&mut queued, last), 2);
        assert_eq!(queued[..2], after);
        assert_eq!(keep_own(&mut before.to_vec(), last), 0);
    }

    // An application that saw a press needs its release, and a loss may hide one.
    #[test]
    fn a_key_that_stays_down_waits_for_another_attempt() {
        let (end, down) = shared(&[key(10, 30, 1)]).unwrap();
        let down = down.unwrap();
        assert_eq!(
            (end, down.as_slice()),
            (Duration::from_micros(1_000_010), &[30][..])
        );
        assert!(owed(&down, &[]).is_empty() && owed(&down, &[key(20, 31, 0)]).is_empty());
        // the release came only to this process, which has to pay it
        assert_eq!(owed(&down, &[key(20, 31, 1), key(30, 30, 0)]), down);
    }

    // The witness lost events and told its last report. The tap of after it only came here, so the
    // applications get it once, and with it the release of a key that they saw go down.
    #[test]
    fn a_loss_of_the_witness_does_not_lose_what_came_after_it() {
        let lost = [key(10, 3, 0), key(20, 30, 1), key(30, 0, 0)].map(|event| EventInputRaw {
            value_type: u16::from(event.source_code == 30),
            ..event
        });
        let end = Duration::from_micros(1_000_030);
        assert_eq!(shared(&lost), Some((end, None)));
        assert_eq!(
            shared(&lost[..2]),
            Some((Duration::from_micros(1_000_020), None))
        );
        let own = [key(40, 31, 1), key(50, 31, 0), key(60, 30, 0)];
        let mut queued = [&lost[..], &own].concat();
        let length = keep_own(&mut queued, end);
        assert_eq!(queued[..length], own);
        let owed = released_first(&own);
        assert_eq!(owed, [30]);
        let paid = super::super::held::changes_to_pay(&owed, &own);
        let paid: Vec<_> = paid
            .iter()
            .filter_map(|meaning| match meaning {
                Meaning::Change(change) => Some((change.code, change.pressed)),
                _ => None,
            })
            .collect();
        assert_eq!(paid, [(30, true), (31, true), (31, false), (30, false)]);
    }

    // A signal interrupts each of the two last readings, and neither a key is lost nor one is given twice.
    #[test]
    fn a_signal_does_not_end_the_last_readings() {
        let (own, shared) = ([key(10, 30, 1)], [key(20, 31, 1)]);
        let answers = |batches: Vec<Option<[EventInputRaw; 1]>>| {
            let mut batches = batches.into_iter();
            move |destination: &mut [EventInputRaw]| {
                let batch = batches.next().ok_or(Errno::AGAIN);
                let batch = batch.and_then(|batch| batch.ok_or(Errno::INTR));
                destination[..1].copy_from_slice(&batch.map_err(ErrorReadingInput::Platform)?);
                Ok(1)
            }
        };
        let mut events = Vec::new();
        read_while(answers(vec![Some(own), None, Some(shared)]), &mut events);
        assert_eq!(events, [own, shared].concat());
        drop_shared(&mut events, first_of(answers(vec![None, Some(shared)])));
        assert_eq!(events, own);
        assert_eq!(first_of(answers(vec![None])), None);
    }

    // Control went up only for this process, and Shift goes up after the keyboard was let go.
    #[test]
    fn a_keyboard_that_is_let_go_still_owes_what_went_up() {
        let (control, shift) = (29, 42);
        let (_, down) = shared(&[key(10, control, 1), key(20, shift, 1)]).unwrap();
        let down = down.unwrap();
        let mut events = vec![key(30, control, 0), key(40, shift, 0)];
        drop_shared(&mut events, Some(key(40, shift, 0)));
        assert_eq!(events, [key(30, control, 0)]);
        assert_eq!(owed(&down, &events), [control]);
        drop_shared(&mut events, None);
        assert_eq!(events.len(), 1);
    }
}
