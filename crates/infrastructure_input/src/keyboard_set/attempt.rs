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
use super::held::{HeldKeys, Meaning, is_release, time};

/// Buttons of mice, gamepads and tablets, without the spare ones of `BTN_MISC`.
const POINTER_BUTTONS: std::ops::Range<u16> = 0x110..0x160;

/// Result of trying one keyboard.
pub(super) enum Attempt {
    Captured(OwnInput, FirstKeys),
    InUse,
    Unsuitable,
}

/// What only this process received while it was taking the keyboard.
#[derive(Debug, Default)]
pub(super) struct FirstKeys {
    pub(super) events: Vec<EventInputRaw>,
    /// The keys whose press went to the applications and whose release did not.
    pub(super) owed: Vec<u16>,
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
        let mut batch = [EventInputRaw::default(); MAX_EVENTS_INPUT];
        for _ in 0..LAST_READS {
            match self.read_from(&mut batch) {
                Ok(length) if length > 0 => events.extend_from_slice(&batch[..length]),
                _ => return,
            }
        }
    }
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
    let Ok(mut witness) = DeviceInput::open_resource(index) else {
        return Attempt::InUse;
    };
    if witness.set_clock_monotonic().is_err()
        || witness.synchronize_state_keys().is_err()
        || !idle(device.synchronize_state_keys())
    {
        return Attempt::InUse;
    }
    let Ok(input) = device.capture_record() else {
        return Attempt::InUse;
    };
    let Some((shared, down)) = last_shared(|batch| witness.read_from(batch)) else {
        return Attempt::InUse;
    };
    let mut input = OwnInput { input, shared };
    if down.is_empty() {
        return Attempt::Captured(input, FirstKeys::default());
    }
    let mut events = Vec::new();
    input.read_the_rest(&mut events);
    if are_released(&down, &events) {
        return Attempt::Captured(input, FirstKeys { events, owed: down });
    }
    Attempt::InUse
}

/// Whether each of these keys goes up in the events. One that stays down would never be released for
/// its application.
fn are_released(down: &[u16], events: &[EventInputRaw]) -> bool {
    down.iter()
        .all(|code| events.iter().any(|event| is_release(*event, *code)))
}

/// Reads what the applications received until the capture, and tells the time of the last event and
/// the keys that are down in them. A loss may hide one, so then nothing is told.
fn last_shared(
    mut read: impl FnMut(&mut [EventInputRaw]) -> Result<usize, ErrorReadingInput>,
) -> Option<(Duration, Vec<u16>)> {
    let mut batch = [EventInputRaw::default(); MAX_EVENTS_INPUT];
    let mut held = HeldKeys::new();
    let mut shared = Duration::ZERO;
    loop {
        match read(&mut batch) {
            Ok(length) => {
                for event in &batch[..length] {
                    shared = shared.max(time(*event));
                    if held.apply(*event) == Meaning::Lost {
                        return None;
                    }
                }
            }
            Err(ErrorReadingInput::Platform(Errno::AGAIN)) => {
                return held.into_codes().map(|down| (shared, down));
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
            input_value: value,
        }
    }

    // Plays what the witness reads before it has nothing else.
    fn shared(events: &[EventInputRaw]) -> Option<(Duration, Vec<u16>)> {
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
        assert_eq!(shared(&[]), Some((Duration::ZERO, vec![])));
        let before = [key(10, 30, 1), key(20, 30, 0)];
        let last = Duration::from_micros(1_000_020);
        assert_eq!(shared(&before), Some((last, vec![])));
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
        assert_eq!(
            (end, down.as_slice()),
            (Duration::from_micros(1_000_010), &[30][..])
        );
        assert!(!are_released(&down, &[]) && !are_released(&down, &[key(20, 31, 0)]));
        // the release came only to this process, which has to pay it
        assert!(are_released(&down, &[key(20, 31, 1), key(30, 30, 0)]));
        let mut lost = [key(10, 3, 0), key(20, 0, 0)];
        for event in &mut lost {
            event.value_type = 0;
        }
        assert_eq!(shared(&lost), None);
        assert_eq!(shared(&lost[..1]), None);
    }
}
