//! Reads the capability and state of the LEDs of an evdev keyboard.

use rustix::ioctl::{Opcode, Updater, ioctl, opcode};

use crate::DeviceInput;

const EV_LED: u16 = 0x11;
const NUM_LOCK: u64 = 1 << 0;
const CAPS_LOCK: u64 = 1 << 1;
const SCROLL_LOCK: u64 = 1 << 2;

// EVIOCGBIT(EV_LED, 8) and EVIOCGLED(8), with the native 64-bit map.
const LED_CAPABILITIES: Opcode = opcode::read::<u64>(b'E', 0x31);
const LED_STATE: Opcode = opcode::read::<u64>(b'E', 0x19);

/// An absent LED is distinguished from a present and off LED.
#[derive(Default)]
pub struct KeyboardLeds {
    pub caps_lock: Option<bool>,
    pub num_lock: Option<bool>,
    pub scroll_lock: Option<bool>,
}

/// Reads the locks of an opened device for observation.
///
/// # Errors
/// Propagates an evdev error without converting it to an LED off.
pub fn read_keyboard_leds(device: &DeviceInput) -> rustix::io::Result<KeyboardLeds> {
    if !device.capabilities().supports_type(EV_LED) {
        return Ok(KeyboardLeds::default());
    }
    let capabilities = read_led_map::<LED_CAPABILITIES>(device)?;
    let active = read_led_map::<LED_STATE>(device)?;
    let read = |mask| (capabilities & mask != 0).then_some(active & mask != 0);
    Ok(KeyboardLeds {
        caps_lock: read(CAPS_LOCK),
        num_lock: read(NUM_LOCK),
        scroll_lock: read(SCROLL_LOCK),
    })
}

// Initializes the output map so that a short return keeps zeros.
fn read_led_map<const REQUEST: Opcode>(device: &DeviceInput) -> rustix::io::Result<u64> {
    let mut map = 0_u64;
    // SAFETY: Only invoked with the two evdev 8-byte read ioctls. The aligned map and the
    // descriptor stay alive during the call, and the kernel does not retain the pointer.
    unsafe { ioctl(device, Updater::<REQUEST, _>::new(&mut map))? };
    Ok(map)
}
