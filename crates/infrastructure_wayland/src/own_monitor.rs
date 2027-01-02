//! A keyboard monitor for the compositors that do not offer one (decision 0120).
//!
//! The caller captures the physical keys and gives them here one by one. This side serves the
//! same D-Bus interface as GNOME and KDE, so the reader does not notice the difference.

mod bus;
mod display;
mod grabs;
mod layout;
mod refresh;
mod seat;
mod unread;
mod wire;
mod x11;

use std::os::fd::BorrowedFd;
use std::time::{Duration, Instant};

use ffi_xkbcommon::ErrorXkb;
use infrastructure_dbus::{ErrorCable, ErrorInput, ErrorOwner, ErrorResponse};
use thiserror::Error;

use crate::coexistence::ErrorWatcher;
use bus::Bus;
use display::Display;
use grabs::{Key, KeyGrabs};
pub use layout::InitialLocks;
use layout::Layout;
use unread::UnreadKeys;

/// Why the monitor could not start or continue.
#[derive(Debug, Error)]
pub enum ErrorOwnMonitor {
    #[error("own_monitor.system")]
    System(#[from] std::io::Error),
    #[error("own_monitor.connection")]
    Connection(#[from] ErrorWatcher),
    #[error("own_monitor.input")]
    Input(#[from] ErrorInput),
    #[error("own_monitor.message")]
    Message(#[from] ErrorCable),
    #[error("own_monitor.owner")]
    Owner(#[from] ErrorOwner),
    #[error("own_monitor.response")]
    Response(#[from] ErrorResponse),
    #[error("own_monitor.layout")]
    Layout(#[from] ErrorXkb),
    #[error("own_monitor.name_taken")]
    NameTaken,
    #[error("own_monitor.rule_refused")]
    RuleRefused,
    #[error("own_monitor.reader_unknown")]
    ReaderUnknown,
    #[error("own_monitor.bus_closed")]
    BusClosed,
    #[error("own_monitor.reader_too_slow")]
    ReaderTooSlow,
}

/// One change of a physical key, with the kernel's code and time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhysicalKey {
    pub code: u16,
    pub pressed: bool,
    /// The key was already down.
    pub repeated: bool,
    pub time: Duration,
}

/// What the monitor listens to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The reader, through the bus.
    Bus,
    /// The display server.
    Seat,
    /// A layout that was read again.
    Layout,
}

/// Fails once the limit has passed. A wait for a source that always has something never expires.
fn check_limit(limit: Instant) -> std::io::Result<()> {
    if Instant::now() < limit {
        Ok(())
    } else {
        Err(std::io::ErrorKind::TimedOut.into())
    }
}

/// The served interface, the active layout and the keys that the reader holds.
pub struct OwnMonitor<'a> {
    bus: Bus<'a>,
    display: Display,
    layout: Layout,
    grabs: KeyGrabs,
    unread: UnreadKeys,
}

impl<'a> OwnMonitor<'a> {
    /// Bytes that the caller lends for received messages.
    pub const STORAGE: usize = bus::STORAGE;

    /// Obtains the layout and then the interface's name, before the limit.
    ///
    /// # Errors
    /// There is no display server with a keyboard, the bus fails or the name has an owner.
    pub fn open(
        address: &str,
        storage: &'a mut [u8],
        locks: InitialLocks,
        limit: Instant,
    ) -> Result<Self, ErrorOwnMonitor> {
        let mut display = Display::open(limit)?;
        let mut layout = Layout::new(display.take_layout().unwrap_or_default(), locks)?;
        display.accept_layout();
        if let Some(group) = display.take_group() {
            let _ = layout.follow_group(group);
        }
        let mut monitor = Self {
            bus: Bus::open(address, storage, limit)?,
            display,
            layout,
            grabs: KeyGrabs::new(),
            unread: UnreadKeys::new(),
        };
        monitor.wait_for_name(limit)?;
        Ok(monitor)
    }

    // Follow the bus until the name is of this service, before the limit.
    fn wait_for_name(&mut self, limit: Instant) -> Result<(), ErrorOwnMonitor> {
        while !self.bus.is_named() {
            check_limit(limit)?;
            // A request that did not fit has to be sent before its answer can come.
            let interest = if self.bus.has_pending() {
                ffi_linux::InterestSocket::Both
            } else {
                ffi_linux::InterestSocket::Reading
            };
            ffi_linux::wait_socket(self.bus.descriptor(), interest, limit)
                .map_err(std::io::Error::from)?;
            self.attend(Source::Bus)?;
        }
        Ok(check_limit(limit)?)
    }

    /// What tells that a source has something, if the display server does not tell it itself.
    #[must_use]
    pub fn descriptor(&self, source: Source) -> Option<BorrowedFd<'_>> {
        match source {
            Source::Bus => Some(self.bus.descriptor()),
            Source::Seat => Some(self.display.descriptor()),
            Source::Layout => self.display.layout_descriptor(),
        }
    }

    /// Whether the bus needs to be told when there is room to write.
    #[must_use]
    pub fn has_pending(&self) -> bool {
        self.bus.has_pending()
    }

    /// Whether the compositor has a keyboard now; it has none while another terminal is visible.
    #[must_use]
    pub fn has_keyboard(&self) -> bool {
        self.display.has_keyboard()
    }

    /// Sends what was waiting and answers the reader's calls, or follows a change of layout. A
    /// layout that cannot be read keeps the previous one.
    ///
    /// # Errors
    /// The bus or the compositor closed the connection or sent something invalid.
    pub fn attend(&mut self, source: Source) -> Result<(), ErrorOwnMonitor> {
        match source {
            Source::Bus => {
                self.bus.flush()?;
                return self.bus.attend(&mut self.grabs);
            }
            Source::Seat => self.display.attend()?,
            Source::Layout => self.display.attend_layout(),
        }
        if let Some(text) = self.display.take_layout()
            && self.layout.replace(text).is_ok()
        {
            self.display.accept_layout();
        }
        if let Some(group) = self.display.take_group() {
            let _ = self.layout.follow_group(group);
        }
        Ok(())
    }

    /// Tells the reader about a key and says whether the application must receive it.
    ///
    /// # Errors
    /// The bus closed the connection or the reader stopped reading its keys.
    pub fn press(&mut self, physical: PhysicalKey) -> Result<bool, ErrorOwnMonitor> {
        let found = self.layout.translate(physical.code);
        let key = Key {
            code: physical.code,
            symbol: found.symbol,
            state: found.state,
            pressed: physical.pressed,
            time: physical.time,
        };
        if physical.repeated {
            // The compositors tell the reader again about each key that it took.
            if self.grabs.repeats(key) {
                self.bus.send_key(key, found)?;
            }
            return Ok(false);
        }
        if self.lets_pass(physical) {
            return Ok(true);
        }
        let verdict = self.grabs.classify(key, self.display.delay());
        if verdict.notified {
            self.bus.send_key(key, found)?;
        }
        // The applications do not see a taken lock, so it does not lock here either.
        let unseen_lock = verdict.taken && is_lock(found.symbol);
        if !verdict.ignored && !unseen_lock {
            self.layout.apply(physical.code, physical.pressed);
        }
        Ok(!verdict.taken)
    }

    // Let a new key pass unread: until the layout of a new keyboard comes nobody knows its meaning.
    fn lets_pass(&mut self, physical: PhysicalKey) -> bool {
        let is_known = self.display.has_keyboard();
        let passes = self
            .unread
            .passes(physical.code, physical.pressed, is_known);
        if passes {
            self.layout.apply(physical.code, physical.pressed);
        }
        passes
    }

    /// The locks that the applications see.
    #[must_use]
    pub fn locks(&self) -> InitialLocks {
        self.layout.locks()
    }
}

// Caps Lock, Shift Lock and Num Lock.
const fn is_lock(symbol: u32) -> bool {
    matches!(symbol, 0xFFE5 | 0xFFE6 | 0xFF7F)
}
