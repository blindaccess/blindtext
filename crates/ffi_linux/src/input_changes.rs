//! Passive invalidation of the `/dev/input` inventory, without opening keyboards.
//!
//! Notifications are not a complete record of additions and removals. After `Changes` or
//! `Overflowed` the consumer must reconcile the inventory.

use std::error::Error;
use std::fmt::{Display, Formatter};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};

use rustix::fs::{Mode, OFlags, fstat, inotify, open, openat};
use rustix::io::{Errno, read};

const FLAGS_DIRECTORY: OFlags = OFlags::PATH
    .union(OFlags::DIRECTORY)
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW);
const INVALIDATION: u32 = inotify::ReadFlags::DELETE_SELF.bits()
    | inotify::ReadFlags::MOVE_SELF.bits()
    | inotify::ReadFlags::UNMOUNT.bits()
    | inotify::ReadFlags::IGNORED.bits();
const OVERFLOW: u32 = inotify::ReadFlags::QUEUE_OVERFLOW.bits();
const LENGTH_HEADER: usize = 16;

/// Result of a single non-blocking read; it does not contain node names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateChangesInput {
    WithoutChanges,
    Changes,
    Overflowed,
    Halted,
    Invalidated,
}

/// Terminal error: the descriptors are already closed when it is returned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorChangesInput {
    Platform(Errno),
    End,
    Protocol,
}

impl Display for ErrorChangesInput {
    fn fmt(&self, value_format: &mut Formatter<'_>) -> std::fmt::Result {
        write!(value_format, "entrada.cambios: {self:?}")
    }
}

impl Error for ErrorChangesInput {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Platform(error) => Some(error),
            Self::End | Self::Protocol => None,
        }
    }
}

#[derive(Debug)]
struct Resources {
    notices: OwnedFd,
    directory: OwnedFd,
    monitoring: i32,
}

#[derive(Debug)]
enum PathDirectory {
    Platform,
    #[cfg(test)]
    Test(std::path::PathBuf),
}

impl PathDirectory {
    fn open_resource(&self) -> rustix::io::Result<OwnedFd> {
        match self {
            Self::Platform => {
                let devices = open("/dev", FLAGS_DIRECTORY, Mode::empty())?;
                openat(devices, "input", FLAGS_DIRECTORY, Mode::empty())
            }
            #[cfg(test)]
            Self::Test(folder) => open(folder, FLAGS_DIRECTORY, Mode::empty()),
        }
    }
}

/// Watch anchored to the opened directory, with RAII closing of both FDs.
#[derive(Debug)]
pub struct ObserverChangesInput {
    resources: Option<Resources>,
    directory_path: PathDirectory,
}

impl ObserverChangesInput {
    /// Opens only `/dev/input`, without following links in `/dev` or `input`.
    ///
    /// Opening and registration belong to control and may allocate memory. The `/proc/self/fd` link
    /// is followed intentionally: it refers to the FD of the already validated directory, which is
    /// kept for the entire watch.
    ///
    /// # Errors
    /// Preserves the original `Errno` of the inotify opening or registration.
    pub fn open_resource() -> rustix::io::Result<Self> {
        Self::from_path(PathDirectory::Platform)
    }

    fn from_path(directory_path: PathDirectory) -> rustix::io::Result<Self> {
        let directory = directory_path.open_resource()?;
        let notices =
            inotify::init(inotify::CreateFlags::NONBLOCK | inotify::CreateFlags::CLOEXEC)?;
        let hyperlink = format!("/proc/self/fd/{}", directory.as_raw_fd());
        let monitoring = inotify::add_watch(&notices, hyperlink.as_str(), flags_monitoring())?;
        Ok(Self {
            resources: Some(Resources {
                notices,
                directory,
                monitoring,
            }),
            directory_path,
        })
    }

    /// Reads at most 4096 bytes in one call; does not allocate memory nor wait.
    ///
    /// `Overflowed` requires full reconciliation. `Invalidated` has already closed both FDs and
    /// requires recreating the watch. Permanent errors are terminal. It does not guarantee an
    /// individual notification for each change in the directory.
    ///
    /// # Errors
    /// Preserves system errors; distinguishes end and malformed records.
    pub fn read_from(&mut self) -> Result<StateChangesInput, ErrorChangesInput> {
        let Some(resources) = self.resources.as_ref() else {
            return Ok(StateChangesInput::Invalidated);
        };
        let mut bytes = [0_u8; 4096];
        let outcome = match read(&resources.notices, &mut bytes) {
            Ok(0) => Err(ErrorChangesInput::End),
            Ok(quantity) => analyze(&bytes[..quantity], resources.monitoring),
            Err(Errno::AGAIN) => Ok(StateChangesInput::WithoutChanges),
            Err(Errno::INTR) => Ok(StateChangesInput::Halted),
            Err(error) => Err(ErrorChangesInput::Platform(error)),
        };
        if outcome.is_err() || outcome == Ok(StateChangesInput::Invalidated) {
            self.shut();
        }
        outcome
    }

    /// Descriptor lent for external waiting; `None` after closing.
    #[must_use]
    pub fn descriptor(&self) -> Option<BorrowedFd<'_>> {
        self.resources
            .as_ref()
            .map(|resources| resources.notices.as_fd())
    }

    /// Compares the identity of the watched directory with a new fixed opening.
    ///
    /// It is control: it may open and close FDs. The consumer checks before and after reconciling;
    /// a `true` does not guarantee future validity.
    ///
    /// # Errors
    /// Returns the original errors from opening or `fstat`, including `ENOENT`.
    pub fn check_validity_directory(&self) -> rustix::io::Result<bool> {
        let Some(resources) = self.resources.as_ref() else {
            return Ok(false);
        };
        let reopened = self.directory_path.open_resource()?;
        let state_current = fstat(reopened)?;
        let state_anchor = fstat(&resources.directory)?;
        Ok(state_current.st_dev == state_anchor.st_dev
            && state_current.st_ino == state_anchor.st_ino)
    }

    /// Closes both FDs; it is idempotent and does not consume pending notifications.
    pub fn shut(&mut self) {
        drop(self.resources.take());
    }

    #[cfg(test)]
    fn open_in(folder: &std::path::Path) -> rustix::io::Result<Self> {
        Self::from_path(PathDirectory::Test(folder.to_path_buf()))
    }
}

fn flags_monitoring() -> inotify::WatchFlags {
    inotify::WatchFlags::CREATE
        | inotify::WatchFlags::DELETE
        | inotify::WatchFlags::MOVED_FROM
        | inotify::WatchFlags::MOVED_TO
        | inotify::WatchFlags::ATTRIB
        | inotify::WatchFlags::DELETE_SELF
        | inotify::WatchFlags::MOVE_SELF
        | inotify::WatchFlags::ONLYDIR
}

fn analyze(bytes: &[u8], monitoring: i32) -> Result<StateChangesInput, ErrorChangesInput> {
    if bytes.is_empty() {
        return Err(ErrorChangesInput::Protocol);
    }
    let mut leftovers_state = bytes;
    let mut current_status = StateChangesInput::Changes;
    while !leftovers_state.is_empty() {
        let (mask, sequence_length) = validate_record(leftovers_state, monitoring)?;
        if mask & INVALIDATION != 0 {
            current_status = StateChangesInput::Invalidated;
        } else if mask & OVERFLOW != 0 && current_status != StateChangesInput::Invalidated {
            current_status = StateChangesInput::Overflowed;
        }
        leftovers_state = &leftovers_state[sequence_length..];
    }
    Ok(current_status)
}

fn validate_record(bytes: &[u8], monitoring: i32) -> Result<(u32, usize), ErrorChangesInput> {
    let header_state = bytes
        .first_chunk::<LENGTH_HEADER>()
        .ok_or(ErrorChangesInput::Protocol)?;
    let descriptor = i32::from_ne_bytes([
        header_state[0],
        header_state[1],
        header_state[2],
        header_state[3],
    ]);
    let mask = u32::from_ne_bytes([
        header_state[4],
        header_state[5],
        header_state[6],
        header_state[7],
    ]);
    let sequence_length = u32::from_ne_bytes([
        header_state[12],
        header_state[13],
        header_state[14],
        header_state[15],
    ]) as usize;
    let total = LENGTH_HEADER
        .checked_add(sequence_length)
        .ok_or(ErrorChangesInput::Protocol)?;
    let registration = bytes.get(..total).ok_or(ErrorChangesInput::Protocol)?;
    validate_descriptor(descriptor, mask, sequence_length, monitoring)?;
    validate_name(&registration[LENGTH_HEADER..])?;
    Ok((mask, total))
}

fn validate_descriptor(
    descriptor: i32,
    mask: u32,
    sequence_length: usize,
    monitoring: i32,
) -> Result<(), ErrorChangesInput> {
    if mask & OVERFLOW != 0 {
        if descriptor != -1 || sequence_length != 0 || mask != OVERFLOW {
            return Err(ErrorChangesInput::Protocol);
        }
    } else if descriptor != monitoring || mask == 0 {
        return Err(ErrorChangesInput::Protocol);
    }
    Ok(())
}

fn validate_name(bytes: &[u8]) -> Result<(), ErrorChangesInput> {
    if bytes.is_empty() {
        return Ok(());
    }
    let end_point = bytes
        .iter()
        .position(|byte| *byte == 0)
        .ok_or(ErrorChangesInput::Protocol)?;
    if !bytes.len().is_multiple_of(4)
        || end_point == 0
        || bytes[end_point..].iter().any(|byte| *byte != 0)
    {
        return Err(ErrorChangesInput::Protocol);
    }
    Ok(())
}

#[cfg(test)]
mod test_suite;
