//! Combines the LEDs queried across the detected keyboards.

use std::path::Path;

use domain::{KeyboardLockState, KeyboardLocks};
use ffi_linux::read_keyboard_leds;

use super::contracts::CauseErrorMonitorKeyboards;
use super::{exploration, inventory::StatePolling};

/// Where the system shows the lights of every keyboard.
const LIGHTS: &str = "/sys/class/leds";

/// Reads the locks of the keyboards, and the lights of the system for what they do not tell.
///
/// # Errors
/// The keyboard inventory could not be traversed, and no light tells anything either. Individual
/// reads that fail are left as unknown if no other keyboard reports that LED.
pub fn read_keyboard_locks() -> Result<KeyboardLocks, CauseErrorMonitorKeyboards> {
    complete(read_keyboards(), || read_lights(Path::new(LIGHTS)))
}

// Fill in each lock that the keyboards did not tell. What they told stays, also a disagreement.
fn complete<E>(
    observed: Result<KeyboardLocks, E>,
    lights: impl FnOnce() -> KeyboardLocks,
) -> Result<KeyboardLocks, E> {
    let known = observed.as_ref().copied().unwrap_or_default();
    let states = [known.caps_lock, known.num_lock, known.scroll_lock];
    if !states.contains(&KeyboardLockState::Unknown) {
        return observed;
    }
    let lights = lights();
    if lights == KeyboardLocks::default() {
        return observed;
    }
    let or = |state, light| match state {
        KeyboardLockState::Unknown => light,
        _ => state,
    };
    Ok(KeyboardLocks {
        caps_lock: or(known.caps_lock, lights.caps_lock),
        num_lock: or(known.num_lock, lights.num_lock),
        scroll_lock: or(known.scroll_lock, lights.scroll_lock),
    })
}

// The locks with the descriptors of a read-only scan.
fn read_keyboards() -> Result<KeyboardLocks, CauseErrorMonitorKeyboards> {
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

// The lights that any user can read, which are there also without access to the keyboards.
fn read_lights(folder: &Path) -> KeyboardLocks {
    let mut locks = KeyboardLocks::default();
    let Ok(entries) = std::fs::read_dir(folder) else {
        return locks;
    };
    for path in entries.flatten().map(|entry| entry.path()) {
        let Some((_, name)) = path.to_str().and_then(|path| path.rsplit_once("::")) else {
            continue;
        };
        let lock = match name {
            "capslock" => &mut locks.caps_lock,
            "numlock" => &mut locks.num_lock,
            "scrolllock" => &mut locks.scroll_lock,
            _ => continue,
        };
        let brightness = std::fs::read_to_string(path.join("brightness")).ok();
        *lock = lock.with_observation(brightness.map(|value| value.trim() != "0"));
    }
    locks
}

#[cfg(test)]
mod test_suite {
    use domain::KeyboardLockState::{Conflicting, Off, On, Unknown};

    use super::*;

    // A scan that fails, or that only finds one light, leaves the rest to the system.
    #[test]
    fn the_lights_complete_what_the_keyboards_do_not_tell() {
        let locks = |caps_lock, num_lock| KeyboardLocks {
            caps_lock,
            num_lock,
            scroll_lock: Unknown,
        };
        let told = |observed: Result<KeyboardLocks, ()>, lights| complete(observed, || lights);
        assert_eq!(told(Err(()), locks(On, Off)), Ok(locks(On, Off)));
        assert_eq!(told(Err(()), locks(Unknown, Unknown)), Err(()));
        let only_num = Ok(locks(Unknown, On));
        assert_eq!(told(only_num, locks(On, Off)), Ok(locks(On, On)));
        let differ = Ok(locks(Conflicting, Unknown));
        assert_eq!(told(differ, locks(On, Off)), Ok(locks(Conflicting, Off)));
    }

    // Each light counts, and a computer without them has no known state.
    #[test]
    fn lights_are_read_without_the_keyboards() {
        let folder = std::env::temp_dir().join(format!("keyboard-lights-{}", std::process::id()));
        for (name, brightness) in [
            ("input3::capslock", "1"),
            ("input3::numlock", "0"),
            ("input9::numlock", "0"),
            ("input3::scrolllock", "0"),
            ("input9::scrolllock", "255"),
            ("platform::micmute", "1"),
        ] {
            std::fs::create_dir_all(folder.join(name)).unwrap();
            std::fs::write(folder.join(name).join("brightness"), brightness).unwrap();
        }
        let locks = read_lights(&folder);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(
            [locks.caps_lock, locks.num_lock, locks.scroll_lock],
            [On, Off, Conflicting]
        );
        assert_eq!(read_lights(&folder).caps_lock, Unknown);
    }
}
