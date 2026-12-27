//! Tries one keyboard, and says whether this process can hold it.

use std::fs;
use std::path::Path;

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
    if !is_foreign(index, own_name) {
        return Attempt::Unsuitable;
    }
    let Ok(device) = DeviceInput::open_resource(index) else {
        return Attempt::Unsuitable;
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

/// Whether a device is certainly not the virtual keyboard of this process.
pub(super) fn is_foreign(index: u32, own_name: &str) -> bool {
    let link = fs::read_link(format!("/sys/class/input/event{index}/device"));
    link.is_ok_and(|path| {
        Path::new(&path)
            .file_name()
            .is_some_and(|name| name != own_name)
    })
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
