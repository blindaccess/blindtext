//! The virtual keyboard that gives the applications the keys that nobody took.

use ffi_linux::{
    ConfigurationKeyboardVirtual, Errno, ErrorEmptyingVirtual, KeyboardVirtual,
    ResultEmptyingVirtual, StateKeyVirtual,
};

use super::{ErrorKeyboardSet, LAST_CODE};

const NAME: &str = "BlindText keyboard";
/// `KEY_UNKNOWN`, which no layout gives a symbol.
const WITHOUT_MEANING: u16 = 240;
/// Writes of one change before taking the virtual keyboard as stalled.
const ATTEMPTS: u16 = 1000;

/// The virtual keyboard.
pub(super) struct Output {
    keyboard: KeyboardVirtual,
}

impl Output {
    /// Creates a keyboard with every key, both wheels and no buttons.
    ///
    /// A volume axis is not copied, because no desktop listens to it: the volume keys are keys.
    pub(super) fn create() -> Result<Self, ErrorKeyboardSet> {
        let codes: Vec<u16> = (1..=LAST_CODE).filter(|code| is_key(*code)).collect();
        let configuration = ConfigurationKeyboardVirtual::new_instance(NAME, &codes)?.with_wheels();
        Ok(Self {
            keyboard: KeyboardVirtual::make(&configuration)?,
        })
    }

    /// The kernel's name of this device.
    pub(super) fn sysname(&self) -> &str {
        self.keyboard.sysname()
    }

    /// Taps a key that changes nothing.
    pub(super) fn tap_without_meaning(&mut self) -> Result<(), ErrorKeyboardSet> {
        self.write(WITHOUT_MEANING, true)?;
        self.write(WITHOUT_MEANING, false)
    }

    /// Sends one change.
    pub(super) fn send(&mut self, code: u16, pressed: bool) -> Result<(), ErrorKeyboardSet> {
        if self.keyboard.supports_key(code) {
            self.write(code, pressed)?;
        }
        Ok(())
    }

    /// Gives one turn of a wheel to the applications.
    pub(super) fn turn(&mut self, wheel: u16, amount: i32) -> Result<(), ErrorKeyboardSet> {
        self.keyboard.enqueue_turn(wheel, amount)?;
        self.flush()
    }

    /// Writes one change completely.
    fn write(&mut self, code: u16, pressed: bool) -> Result<(), ErrorKeyboardSet> {
        let state = if pressed {
            StateKeyVirtual::PressedKey
        } else {
            StateKeyVirtual::ReleasedResource
        };
        self.keyboard.enqueue_key(code, state)?;
        self.flush()
    }

    /// Empties the pending report.
    fn flush(&mut self) -> Result<(), ErrorKeyboardSet> {
        for _ in 0..ATTEMPTS {
            match self.keyboard.empty_pending() {
                Ok(ResultEmptyingVirtual::CompleteItem) => return Ok(()),
                Ok(ResultEmptyingVirtual::Pending)
                | Err(ErrorEmptyingVirtual::Platform(Errno::INTR)) => std::thread::yield_now(),
                Err(error) => return Err(ErrorKeyboardSet::Output(error)),
            }
        }
        // The service ends, and the kernel gives the keyboards back.
        let stalled = ErrorEmptyingVirtual::Platform(Errno::AGAIN);
        Err(ErrorKeyboardSet::Output(stalled))
    }
}

/// Excludes the buttons, which would make the compositor see a mouse or a gamepad.
pub(super) const fn is_key(code: u16) -> bool {
    matches!(code, 1..=0xFF | 0x160..=0x21F | 0x230..=0x2BF)
}

#[cfg(test)]
mod test_suite {
    use super::is_key;

    #[test]
    fn the_virtual_keyboard_has_keys_and_no_buttons() {
        for key in [1, 30, 110, 0xFF, 0x160, 0x200] {
            assert!(is_key(key));
        }
        for button in [0, 0x100, 0x110, 0x130, 0x145, 0x220, 0x2C0] {
            assert!(!is_key(button));
        }
    }
}
