//! Bounded traversal of canonical names, separate from the reconciliation.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;

use ffi_linux::{DeviceInput, Errno, IdentityInput, input_identity};

use super::contracts::{
    CauseErrorMonitorKeyboards, CauseProblemKeyboard, MAX_ENTRIES_EXPLORED, MAX_KEYBOARDS_DETECTED,
};
use super::inventory::{Observation, StatePolling};

pub(super) type ObservationInput = Observation<DeviceInput, IdentityInput>;

pub(super) fn explore() -> Result<Vec<ObservationInput>, CauseErrorMonitorKeyboards> {
    let directory = std::fs::read_dir("/dev/input").map_err(|error| error_directory(&error))?;
    let mut observations = Vec::new();
    let mut keyboards = 0;
    for (item_position, input_entry) in directory.enumerate() {
        if item_position >= MAX_ENTRIES_EXPLORED {
            return Err(CauseErrorMonitorKeyboards::LimitEntries);
        }
        let input_entry = input_entry.map_err(|error| error_directory(&error))?;
        let Some(item_index) = index_event(&input_entry.file_name()) else {
            continue;
        };
        let current_status = sondear(item_index);
        if matches!(current_status, StatePolling::Keyboard { .. }) {
            keyboards += 1;
            if keyboards > MAX_KEYBOARDS_DETECTED {
                return Err(CauseErrorMonitorKeyboards::LimitKeyboards);
            }
        }
        observations.push(Observation {
            item_index,
            current_status,
        });
    }
    observations.sort_unstable_by_key(|observation| observation.item_index);
    Ok(observations)
}

fn sondear(item_index: u32) -> StatePolling<DeviceInput, IdentityInput> {
    let device = match DeviceInput::open_resource(item_index) {
        Ok(device) => device,
        Err(error) => return StatePolling::Uncertain(classify_error(error)),
    };
    if !device.capabilities().is_keyboard() {
        return StatePolling::NoKeyboard;
    }
    match input_identity(&device) {
        Ok(identity) => StatePolling::Keyboard {
            descriptor: device,
            identity,
        },
        Err(error) => StatePolling::Uncertain(classify_error(error)),
    }
}

fn classify_error(error: Errno) -> CauseProblemKeyboard {
    match error {
        Errno::ACCESS | Errno::PERM => CauseProblemKeyboard::AccessDenied(error),
        Errno::NOENT | Errno::NODEV => CauseProblemKeyboard::Race(error),
        _ => CauseProblemKeyboard::Query(error),
    }
}

fn error_directory(error: &std::io::Error) -> CauseErrorMonitorKeyboards {
    let source_code = error.raw_os_error().unwrap_or(Errno::IO.raw_os_error());
    CauseErrorMonitorKeyboards::FolderState(Errno::from_raw_os_error(source_code))
}

fn index_event(object_name: &OsStr) -> Option<u32> {
    let numerals = object_name.as_bytes().strip_prefix(b"event")?;
    if numerals.is_empty() || (numerals.len() > 1 && numerals[0] == b'0') {
        return None;
    }
    numerals.iter().try_fold(0_u32, |item_index, &numeral| {
        if !numeral.is_ascii_digit() {
            return None;
        }
        item_index
            .checked_mul(10)?
            .checked_add(u32::from(numeral - b'0'))
    })
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn accepts_only_canonical_representable_names() {
        assert_eq!(index_event(OsStr::new("event0")), Some(0));
        assert_eq!(index_event(OsStr::new("event4294967295")), Some(u32::MAX));
        for object_name in ["event", "event01", "event-1", "event1x", "event4294967296"] {
            assert_eq!(index_event(OsStr::new(object_name)), None);
        }
    }
}
