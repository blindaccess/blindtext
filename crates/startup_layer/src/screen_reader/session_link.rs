//! The connection with the session bus.

use std::thread::Thread;

use application_layer::session_bus::SessionBus;
use infrastructure_wayland::coexistence::{self, ReaderOwnershipError, Watcher};
use reader_loop::surroundings::SessionRefused;

pub(super) const SESSION_BUS: &str = "DBUS_SESSION_BUS_ADDRESS";

/// Connects with the optional session bus, which wakes the thread of the reader.
pub(super) fn connect(reader: &Thread) -> Option<Watcher> {
    std::env::var_os(SESSION_BUS)?;
    coexistence::watch(reader).ok()
}

/// Connects again after a loss, and takes the name of the reader if it had one.
pub(super) fn reconnect(
    reader: &Thread,
    takes_name: bool,
) -> Result<Box<dyn SessionBus>, SessionRefused> {
    let mut watcher = connect(reader).ok_or(SessionRefused::Unreachable)?;
    if takes_name {
        watcher.claim_reader(false).map_err(|error| match error {
            ReaderOwnershipError::AlreadyOwned => SessionRefused::Replaced,
            _ => SessionRefused::Unreachable,
        })?;
        // the loop already runs
        watcher.accept_replacement();
    }
    Ok(Box::new(watcher))
}
