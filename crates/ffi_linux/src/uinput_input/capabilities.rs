//! What the virtual keyboard says that it can do, declared before it exists.

use std::os::fd::OwnedFd;

use rustix::ioctl::{IntegerSetter, ioctl, opcode};

use super::{ConfigurationKeyboardVirtual, MAX_CODE_KEY, TYPE_KEY, TYPE_RELATIVE, WHEELS, has_key};

const ACTIVATE_TYPE: rustix::ioctl::Opcode = opcode::write::<i32>(b'U', 100);
const ACTIVATE_KEY: rustix::ioctl::Opcode = opcode::write::<i32>(b'U', 101);
const ACTIVATE_RELATIVE: rustix::ioctl::Opcode = opcode::write::<i32>(b'U', 102);

// Declare the keys and, if they were asked for, the wheels.
pub(super) fn configure_capabilities(
    descriptor: &OwnedFd,
    configuration: &ConfigurationKeyboardVirtual,
) -> rustix::io::Result<()> {
    activate::<ACTIVATE_TYPE>(descriptor, TYPE_KEY)?;
    for source_code in 1..=MAX_CODE_KEY {
        if has_key(&configuration.keycaps, source_code) {
            activate::<ACTIVATE_KEY>(descriptor, source_code)?;
        }
    }
    if configuration.wheels {
        activate::<ACTIVATE_TYPE>(descriptor, TYPE_RELATIVE)?;
        for wheel in WHEELS {
            activate::<ACTIVATE_RELATIVE>(descriptor, wheel)?;
        }
    }
    Ok(())
}

// Declare one type or one code.
fn activate<const REQUEST: rustix::ioctl::Opcode>(
    descriptor: &OwnedFd,
    code: u16,
) -> rustix::io::Result<()> {
    // SAFETY: REQUEST is UI_SET_EVBIT, UI_SET_KEYBIT or UI_SET_RELBIT. Although their macros say
    // _IOW(int), uinput_ioctl_handler takes a scalar, so no memory of the user is read. The code
    // comes from the validated lists of this module, and the device was not created yet.
    unsafe {
        ioctl(
            descriptor,
            IntegerSetter::<REQUEST>::new_usize(usize::from(code)),
        )
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    #[test]
    fn opcodes_match_linux_uapi() {
        assert_eq!(ACTIVATE_TYPE, 0x4004_5564);
        assert_eq!(ACTIVATE_KEY, 0x4004_5565);
        assert_eq!(ACTIVATE_RELATIVE, 0x4004_5566);
    }
}
