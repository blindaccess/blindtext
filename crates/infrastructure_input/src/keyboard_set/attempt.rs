//! Tries one keyboard, and says whether this process can hold it.

use std::fs;
use std::io::{self, ErrorKind};

use ffi_linux::{CapabilitiesInput, CaptureInput, DeviceInput, Errno, StateKeysInput};

/// Buttons of mice, gamepads and tablets, without the spare ones of `BTN_MISC`.
const POINTER_BUTTONS: std::ops::Range<u16> = 0x110..0x160;

/// Result of trying one keyboard.
pub(super) enum Attempt {
    Captured(CaptureInput),
    InUse,
    Unsuitable,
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
    if !idle(device.synchronize_state_keys()) {
        return Attempt::InUse;
    }
    match device.capture_record() {
        Ok(input) if idle(input.synchronize_state_keys()) => Attempt::Captured(input),
        _ => Attempt::InUse,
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
        // it is gone, or this user may not read it
        Err(Errno::NOENT | Errno::NODEV | Errno::NXIO | Errno::ACCESS | Errno::PERM) => Ok(None),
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
