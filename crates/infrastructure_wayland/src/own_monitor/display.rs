//! Where the layout comes from: a Wayland compositor or an X11 server.

use std::env;
use std::io;
use std::os::fd::BorrowedFd;
use std::time::{Duration, Instant};

use super::seat::{DEFAULT_DELAY, Seat};
use super::x11::X11Display;

/// The display server of this session.
pub(super) enum Display {
    Wayland(Seat),
    X11(X11Display),
}

impl Display {
    /// Prefers Wayland, because its sessions also have an X11 server.
    pub(super) fn open(limit: Instant) -> io::Result<Self> {
        if env::var_os("WAYLAND_DISPLAY").is_some() {
            return Seat::open(limit).map(Self::Wayland);
        }
        X11Display::open(limit).map(Self::X11)
    }

    /// The connection to watch.
    pub(super) fn descriptor(&self) -> BorrowedFd<'_> {
        match self {
            Self::Wayland(seat) => seat.descriptor(),
            Self::X11(display) => display.descriptor(),
        }
    }

    /// What tells that a layout was read again, where another program has to give it.
    pub(super) fn layout_descriptor(&self) -> Option<BorrowedFd<'_>> {
        match self {
            Self::Wayland(_) => None,
            Self::X11(display) => Some(display.layout_descriptor()),
        }
    }

    /// Takes the layout that was read again.
    pub(super) fn attend_layout(&mut self) {
        if let Self::X11(display) = self {
            display.attend_layout();
        }
    }

    /// Reads what the server sent.
    pub(super) fn attend(&mut self) -> io::Result<()> {
        match self {
            Self::Wayland(seat) => seat.attend(),
            Self::X11(display) => display.attend(),
        }
    }

    /// The newest layout, if it changed since the last call.
    pub(super) fn take_layout(&mut self) -> Option<Vec<u8>> {
        match self {
            Self::Wayland(seat) => seat.take_layout(),
            Self::X11(display) => display.take_layout(),
        }
    }

    /// Notes that the layout that was taken is in force.
    pub(super) const fn accept_layout(&mut self) {
        if let Self::Wayland(seat) = self {
            seat.accept_layout();
        }
    }

    /// The group that the server uses, if it told another one since the last call. A Wayland
    /// compositor only tells it to the window that has the keyboard.
    pub(super) fn take_group(&mut self) -> Option<u32> {
        match self {
            Self::Wayland(_) => None,
            Self::X11(display) => display.take_group(),
        }
    }

    /// Whether the applications have a keyboard now; an X11 server never takes it away.
    pub(super) fn has_keyboard(&self) -> bool {
        match self {
            Self::Wayland(seat) => seat.has_keyboard(),
            Self::X11(_) => true,
        }
    }

    /// Time for a second tap.
    pub(super) fn delay(&self) -> Duration {
        match self {
            Self::Wayland(seat) => seat.delay,
            Self::X11(_) => DEFAULT_DELAY,
        }
    }
}
