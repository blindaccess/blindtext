//! Set up session bus ownership before mounting the voice and keyboard.

use std::error::Error;
use std::time::{Duration, Instant};

use concurrency::Consumer;
use infrastructure_wayland::coexistence::{self, ReaderOwnershipError, Watcher};
use messages::language::SessionLanguage;
use messages::screen_reader::{reader_already_running, reader_ownership_failure};

use super::event_loop::{Coexistence, ReaderLoop};
use super::input_entry::Keyboard;
use super::thread_priority::ThreadPriority;

const SESSION_BUS: &str = "DBUS_SESSION_BUS_ADDRESS";
const CONNECTION_ATTEMPTS: u8 = 5;
const CONNECTION_PAUSE: Duration = Duration::from_millis(200);

// Keep diagnostics outside named ownership of the real reader.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ReaderLaunch {
    Diagnostic,
    Standard,
    Replace,
}

/// The connection with the session bus, and the clipboard changes that it brings.
pub(crate) struct SessionLink {
    pub(super) clipboard_changes: Consumer<Instant>,
    pub(super) watcher: Watcher,
}

// The connection, if there is one, whether this reader has a name in the bus, and whether Orca was
// already there.
pub(super) struct InitialCoexistence {
    link: Option<SessionLink>,
    has_name: bool,
    pub(super) orca: bool,
}

// Attach the existing Orca and clipboard event paths.
pub(super) fn with_coexistence(
    event_loop: ReaderLoop,
    keyboard: Keyboard,
    without_keyboard: bool,
    initial: InitialCoexistence,
    priority: ThreadPriority,
) -> ReaderLoop {
    // Only what the reader has already done: an Orca that came later is still to be followed.
    let current_status = domain::StateKeyboard {
        have: !without_keyboard,
        orca: initial.orca,
    };
    let (link, has_name) = (initial.link, initial.has_name);
    let coexistence = Coexistence::new_instance(link, has_name, keyboard, current_status, priority);
    event_loop.with_coexistence(coexistence)
}

// Acquire ownership or fail before mounting resources during a handoff.
pub(super) fn start_coexistence(
    launch: ReaderLaunch,
    language: SessionLanguage,
) -> Result<InitialCoexistence, Box<dyn Error>> {
    let replace = launch == ReaderLaunch::Replace;
    let has_name = launch != ReaderLaunch::Diagnostic;
    let mut link = connect_with_patience();
    if link.is_none() && replace {
        return Err(reader_ownership_failure(language).into());
    }
    if let Some(link) = link.as_mut().filter(|_| has_name) {
        link.watcher
            .claim_reader(replace)
            .map_err(|failure| match failure {
                ReaderOwnershipError::AlreadyOwned if !replace => reader_already_running(language),
                _ => reader_ownership_failure(language),
            })?;
    }
    let orca = link
        .as_ref()
        .is_some_and(|link| link.watcher.look_at_orca().is_present);
    Ok(InitialCoexistence {
        link,
        has_name,
        orca,
    })
}

// Try again if there is a session bus that did not answer, as while the session is starting.
fn connect_with_patience() -> Option<SessionLink> {
    std::env::var_os(SESSION_BUS)?;
    for _ in 1..CONNECTION_ATTEMPTS {
        if let Some(connection) = connect() {
            return Some(connection);
        }
        std::thread::sleep(CONNECTION_PAUSE);
    }
    connect()
}

// Connect to the optional session bus before audio and input workers start.
pub(super) fn connect() -> Option<SessionLink> {
    std::env::var_os(SESSION_BUS)?;
    let (changes, clipboard_changes) = coexistence::ring_of_notifications(8).ok()?;
    Some(SessionLink {
        clipboard_changes,
        watcher: coexistence::watch(changes).ok()?,
    })
}
