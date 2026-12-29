//! A key as the reader receives it, with the map of the session already applied.

use std::num::NonZeroU32;

/// A key that goes down or up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub released_resource: bool,
    pub current_status: u32,
    pub symbol: u32,
    pub unichar: u32,
    pub source_code: u16,
}

impl KeyEvent {
    /// The character that the key writes, if it writes one.
    #[must_use]
    pub fn character(self) -> Option<char> {
        char::from_u32(self.unichar).filter(|_| self.unichar != 0)
    }

    /// Queries num lock with an explicit mask of the current map.
    ///
    /// `None` means unknown mapping; mod2 is not assumed and the original state is not changed. If
    /// the map assigns several equivalent bits, one active in the given mask is enough.
    #[must_use]
    pub fn lock_numeric_active(self, mask: Option<NonZeroU32>) -> Option<bool> {
        mask.map(|mask| self.current_status & mask.get() != 0)
    }

    /// Tells whether the key is one of the two Control keys.
    #[must_use]
    pub const fn control_check(self) -> bool {
        matches!(self.symbol, 0xFFE3 | 0xFFE4)
    }

    /// Tells whether the key goes down.
    #[must_use]
    pub const fn pressed_key(self) -> bool {
        !self.released_resource
    }
}
