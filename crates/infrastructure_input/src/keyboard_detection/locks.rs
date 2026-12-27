//! Combines the LEDs queried across the detected keyboards.

use domain::KeyboardLocks;
use ffi_linux::read_keyboard_leds;

use super::contracts::CauseErrorMonitorKeyboards;
use super::{exploration, inventory::StatePolling};

/// Reads the locks with the descriptors of a read-only scan.
///
/// # Errors
/// The keyboard inventory could not be traversed. Individual reads that fail are left as unknown if
/// no other keyboard reports that LED.
pub fn read_keyboard_locks() -> Result<KeyboardLocks, CauseErrorMonitorKeyboards> {
    let mut locks = KeyboardLocks::default();
    for result in exploration::explore()? {
        let StatePolling::Keyboard { descriptor, .. } = result.current_status else {
            continue;
        };
        let Ok(leds) = read_keyboard_leds(&descriptor) else {
            continue;
        };
        locks.caps_lock = locks.caps_lock.with_observation(leds.caps_lock);
        locks.num_lock = locks.num_lock.with_observation(leds.num_lock);
        locks.scroll_lock = locks.scroll_lock.with_observation(leds.scroll_lock);
    }
    Ok(locks)
}
