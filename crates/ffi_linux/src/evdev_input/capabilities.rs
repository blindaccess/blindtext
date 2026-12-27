//! What an input device says that it can do.

use std::os::fd::OwnedFd;

use rustix::ioctl::{Updater, ioctl, opcode};

use super::{MAX_CODE_KEY, MAX_TYPE_EVENT, TYPE_KEY, WORDS_KEYS, has_bit};

pub(super) const QUERY_TYPES: rustix::ioctl::Opcode = opcode::read::<[u64; 1]>(b'E', 0x20);
pub(super) const QUERY_KEYS: rustix::ioctl::Opcode = opcode::read::<[u64; WORDS_KEYS]>(b'E', 0x21);
// EV_REL and EV_ABS have fewer than 64 codes each.
const QUERY_RELATIVE: rustix::ioctl::Opcode = opcode::read::<[u64; 1]>(b'E', 0x22);
const QUERY_ABSOLUTE: rustix::ioctl::Opcode = opcode::read::<[u64; 1]>(b'E', 0x23);
// REL_X and REL_Y, or ABS_X and ABS_Y.
const PLANE_AXES: u64 = 0b11;
const TYPE_RELATIVE: u16 = 2;
const TYPE_ABSOLUTE: u16 = 3;

/// Bounded capabilities of a device, queried when opening it.
///
/// The maps are native words, also on big-endian machines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilitiesInput {
    pub(super) types: [u64; 1],
    pub(super) keycaps: [u64; WORDS_KEYS],
    pub(super) relative: [u64; 1],
    pub(super) absolute: [u64; 1],
}

impl CapabilitiesInput {
    /// Whether it has an axis that moves a pointer, not only a wheel or a volume control.
    #[must_use]
    pub const fn moves_pointer(&self) -> bool {
        (self.relative[0] | self.absolute[0]) & PLANE_AXES != 0
    }

    /// Indicates whether the device announces this known event type.
    #[must_use]
    pub fn supports_type(&self, value_type: u16) -> bool {
        value_type <= MAX_TYPE_EVENT && has_bit(&self.types, value_type)
    }

    /// Indicates whether it announces this known `KEY_*` or `BTN_*` code.
    #[must_use]
    pub fn supports_key(&self, source_code: u16) -> bool {
        self.supports_type(TYPE_KEY)
            && source_code <= MAX_CODE_KEY
            && has_bit(&self.keycaps, source_code)
    }

    /// Classifies a full keyboard by `EV_KEY` and codes 1–31.
    ///
    /// `EV_KEY` alone also appears on mice and gamepads. This conservative criterion matches the
    /// udev `ID_INPUT_KEYBOARD` classification; it does not identify numeric keypads nor devices
    /// adapted with few keys.
    #[must_use]
    pub fn is_keyboard(&self) -> bool {
        self.supports_type(TYPE_KEY) && (1..=31).all(|source_code| self.supports_key(source_code))
    }
}

pub(super) fn query_capabilities(descriptor: &OwnedFd) -> rustix::io::Result<CapabilitiesInput> {
    // EVIOCGBIT may write fewer bytes than requested: the rest remains zero. Getter is not used,
    // since it presumes that the entire output value is initialized.
    let mut capabilities = CapabilitiesInput {
        types: [0; 1],
        keycaps: [0; WORDS_KEYS],
        relative: [0; 1],
        absolute: [0; 1],
    };
    // SAFETY: CONSULTAR_TIPOS is EVIOCGBIT(0, 8); the FD belongs to the input subsystem, and the
    // map lives, is initialized and has the 8 encoded bytes. Updater keeps the mutable borrow
    // during the call; it does not read pointers.
    unsafe {
        ioctl(
            descriptor,
            Updater::<QUERY_TYPES, _>::new(&mut capabilities.types),
        )?;
    }
    if capabilities.supports_type(TYPE_KEY) {
        // SAFETY: CONSULTAR_TECLAS is EVIOCGBIT(EV_KEY, 96); the FD has already responded to the
        // evdev ioctl. The initialized map owns 96 bytes and stays alive during the mutable borrow;
        // the kernel cannot exceed that length.
        unsafe {
            ioctl(
                descriptor,
                Updater::<QUERY_KEYS, _>::new(&mut capabilities.keycaps),
            )?;
        }
    }
    if capabilities.supports_type(TYPE_RELATIVE) {
        // SAFETY: QUERY_RELATIVE is EVIOCGBIT(EV_REL, 8), and the map has 8 bytes borrowed for the call.
        unsafe {
            ioctl(
                descriptor,
                Updater::<QUERY_RELATIVE, _>::new(&mut capabilities.relative),
            )?;
        }
    }
    if capabilities.supports_type(TYPE_ABSOLUTE) {
        // SAFETY: QUERY_ABSOLUTE is EVIOCGBIT(EV_ABS, 8), and the map has 8 bytes borrowed for the call.
        unsafe {
            ioctl(
                descriptor,
                Updater::<QUERY_ABSOLUTE, _>::new(&mut capabilities.absolute),
            )?;
        }
    }
    Ok(capabilities)
}
