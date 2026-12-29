//! Set up session bus ownership before mounting the voice and keyboard.

use std::error::Error;
use std::time::Duration;

use application_layer::session_bus::SessionBus;
use infrastructure_wayland::coexistence::{ReaderOwnershipError, Watcher};
use messages::language::SessionLanguage;
use messages::screen_reader::{reader_already_running, reader_ownership_failure};

use reader_loop::event_loop::{Coexistence, ReaderLoop};
use reader_loop::surroundings::{ReaderLaunch, Surroundings};

use super::keyboard::Keyboard;
use super::session_link::{SESSION_BUS, connect, reconnect};
use super::thread_priority::ThreadPriority;

const CONNECTION_ATTEMPTS: u8 = 5;
const CONNECTION_PAUSE: Duration = Duration::from_millis(200);

// The connection, if there is one, whether this reader has a name in the bus, and whether Orca was
// already there.
pub(super) struct InitialCoexistence {
    session: Option<Watcher>,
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
    let has_name = initial.has_name;
    let session = initial
        .session
        .map(|session| Box::new(session) as Box<dyn SessionBus>);
    let surroundings = Surroundings {
        session,
        connect: reconnect,
        has_name,
        keyboard: Box::new(keyboard),
        priority: Box::new(priority),
    };
    let coexistence = Coexistence::new(surroundings, current_status);
    // only a diagnostic has no name in the bus
    event_loop
        .with_coexistence(coexistence)
        .with_fixed_voice(!has_name)
}

// Acquire ownership or fail before mounting resources during a handoff.
pub(super) fn start_coexistence(
    launch: ReaderLaunch,
    language: SessionLanguage,
) -> Result<InitialCoexistence, Box<dyn Error>> {
    let replace = launch == ReaderLaunch::Replace;
    let has_name = launch != ReaderLaunch::Diagnostic;
    let mut session = connect_with_patience();
    if session.is_none() && replace {
        return Err(reader_ownership_failure(language).into());
    }
    if let Some(session) = session.as_mut().filter(|_| has_name) {
        session
            .claim_reader(replace)
            .map_err(|failure| match failure {
                ReaderOwnershipError::AlreadyOwned if !replace => reader_already_running(language),
                _ => reader_ownership_failure(language),
            })?;
    }
    let orca = session
        .as_ref()
        .is_some_and(|session| session.look_at_orca().is_present);
    Ok(InitialCoexistence {
        session,
        has_name,
        orca,
    })
}

// Try again if there is a session bus that did not answer, as while the session is starting.
fn connect_with_patience() -> Option<Watcher> {
    std::env::var_os(SESSION_BUS)?;
    for _ in 1..CONNECTION_ATTEMPTS {
        if let Some(connection) = connect(&std::thread::current()) {
            return Some(connection);
        }
        std::thread::sleep(CONNECTION_PAUSE);
    }
    connect(&std::thread::current())
}
