//! Identity of the evdev node queried on the opened descriptor.

use std::os::fd::AsFd;

use rustix::fs::fstat;
use rustix::io::Errno;

use crate::DeviceInput;

/// fstat data to compare openings, without authority or permanent identity.
///
/// Continuity is only compared while the previous opening is kept. An `eventN` index or a device
/// number may be reused after removal. These fields do not grant permissions nor prove that a
/// keyboard is trustworthy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdentityInput {
    /// File system of the node, `st_dev`.
    pub system_files: u64,
    /// Inode of the opened node, `st_ino`.
    pub inode_record: u64,
    /// Special device number, `st_rdev`.
    pub number_device: u64,
}

/// Queries the same descriptor that evdev validated on opening, without resolving the path again.
///
/// Control operation: does not read events nor alter the state or capture.
///
/// # Errors
/// Preserves the fstat error; a failure does not produce an empty identity.
pub fn input_identity(device: &DeviceInput) -> Result<IdentityInput, Errno> {
    let current_status = fstat(device.as_fd())?;
    Ok(IdentityInput {
        system_files: current_status.st_dev,
        inode_record: current_status.st_ino,
        number_device: current_status.st_rdev,
    })
}
