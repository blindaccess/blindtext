//! Which movement of the cursor answers which key, and which place has its text asked.
//!
//! One question is on its way at a time: the last movement wins and waits for the reply before it. What
//! an application does not answer is asked once more. The questions, the voice and the clock are of the
//! caller.

mod insistence;
mod text_arrival;

use std::time::Instant;

use crate::navigation_keys::{Navigation, NavigationKeys};
pub use insistence::{Insistence, InsistenceTurn};
pub use text_arrival::{KeptKeys, TextArrival};

/// The place of a cursor that the application has not told.
pub const AT_CARET: i32 = -1;

/// A movement of the cursor, as the application told it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorMovement {
    pub hour: Instant,
    /// The same moment, in the clock of the keys.
    pub arrival_ns: u64,
    pub displacement: i32,
    /// The desktop moved it, and not the user.
    pub is_system: bool,
}

/// A place of the cursor whose text is asked, and what the user wants of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaceAsked {
    pub movement: CursorMovement,
    pub navigation: Navigation,
}

/// The keys that wait for the cursor and the movements that wait to be read.
#[derive(Debug, Default)]
pub struct CursorMoves {
    keys: NavigationKeys,
    pending: Option<CursorMovement>,
    /// The last movement without a key, whose notice may be late.
    alone: Option<CursorMovement>,
    /// The last place that came while the application answers another.
    next: Option<PlaceAsked>,
}

impl CursorMoves {
    /// Takes a key of the application. Tells whether what is on its way still answers something: a key
    /// that moves nothing leaves it behind, unless it is the one that brought the cursor to this text.
    pub fn press(
        &mut self,
        (symbol, status): (u32, u32),
        arrival_ns: u64,
        text: &TextArrival,
    ) -> bool {
        if self.keys.press(symbol, status, arrival_ns) {
            let alone = self.alone.take();
            self.pending = self.pending.or(alone);
            return true;
        }
        text.is_awaited()
            && self
                .pending
                .is_some_and(|movement| movement.arrival_ns >= arrival_ns)
    }

    /// The application no longer repeats a key.
    pub fn release(&mut self, symbol: u32, time_ns: u64) {
        self.keys.release(symbol, time_ns);
    }

    /// Takes the last movement of a batch, in the place of the one before.
    pub const fn note(&mut self, movement: CursorMovement) {
        self.pending = Some(movement);
    }

    /// Tells whether a movement waits to be decided.
    #[must_use]
    pub const fn is_waiting(&self) -> bool {
        self.pending.is_some()
    }

    /// Decides on the movement that waits. Returns the place to ask now: with a question on its way, it
    /// is kept for later, because the application answers in order.
    pub fn take_place(
        &mut self,
        text: &mut TextArrival,
        in_terminal: bool,
        is_busy: bool,
    ) -> Option<PlaceAsked> {
        let movement = self.pending.take().filter(|movement| !movement.is_system)?;
        let arrival_ns = movement.arrival_ns;
        let navigation = self
            .keys
            .take(arrival_ns, movement.displacement, in_terminal);
        let Some(navigation) = text.take_arrival(navigation, arrival_ns) else {
            self.alone = Some(movement);
            return None;
        };
        let place = PlaceAsked {
            movement,
            navigation,
        };
        if is_busy {
            self.next = Some(place);
            return None;
        }
        Some(place)
    }

    /// Takes the place that waited for the reply before it.
    pub const fn take_next(&mut self) -> Option<PlaceAsked> {
        self.next.take()
    }

    /// Leaves the movements that were not answered.
    pub const fn cancel(&mut self) {
        self.pending = None;
        self.next = None;
    }

    /// Leaves a movement to a place that cannot be asked. Tells whether a key waited for it.
    pub fn leave_unreachable(&mut self, arrival_ns: u64) -> bool {
        let is_awaited = self.keys.waits(arrival_ns);
        self.cancel();
        self.forget_keys();
        self.keys.forget_offset();
        is_awaited
    }

    /// Leaves the keys whose movement has not come.
    pub fn forget_keys(&mut self) {
        self.keys.clear();
        self.alone = None;
    }

    /// Takes any place as new, because the cursor is in another text now. The place that waited for a
    /// reply was of the text before.
    pub const fn leave_text(&mut self) {
        self.next = None;
        self.keys.forget_offset();
    }
}

#[cfg(test)]
mod test_suite;
