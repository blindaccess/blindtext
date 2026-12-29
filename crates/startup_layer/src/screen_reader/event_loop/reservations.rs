//! reserve measurement of a focus's path (f11.031).
//!
//! with the feature `count-reservations` the binary installs the counting allocator and the loop wraps
//! each stretch of the focus: from when the batch brings the event until the voice accepts the
//! order. the second part adds to the same focus. when each focus closes, the measured foci, those
//! that reserved, and the maximum of a single focus are counted. without the feature, `measure` is
//! the identity and there is no state or cost: the result passes through unchanged.

use std::error::Error;

use super::ReaderLoop;

/// runs the operation and returns its result together with the thread's reserves.
#[cfg(feature = "count-reservations")]
pub(super) fn measure<T>(operation: impl FnOnce() -> T) -> (T, usize) {
    ffi_linux::count_reservations(operation)
}

/// without the feature there is no counting allocator: the identity, stateless.
#[cfg(not(feature = "count-reservations"))]
pub(super) fn measure<T>(operation: impl FnOnce() -> T) -> (T, usize) {
    (operation(), 0)
}

/// with the feature, the batch's stretch is measured and the focus in progress is opened.
#[cfg(feature = "count-reservations")]
impl ReaderLoop {
    pub(super) fn handle_events_measured(&mut self) -> Result<(), Box<dyn Error>> {
        let (outcome, reservations) = measure(|| self.handle_events());
        let there_was_focus = outcome?;
        if there_was_focus {
            self.close_measurement_focus();
            self.reservations = (reservations, true);
        }
        Ok(())
    }

    /// adds the second part's reserves to the focus in progress.
    pub(super) fn note_reservations_second(&mut self, reservations: usize) {
        if self.reservations.1 {
            self.reservations.0 = self.reservations.0.saturating_add(reservations);
        }
    }

    /// closes the focus in progress and counts it.
    pub(super) fn close_measurement_focus(&mut self) {
        if !self.reservations.1 {
            return;
        }
        self.reservations.1 = false;
        self.counters.focuses_measured = self.counters.focuses_measured.saturating_add(1);
        if self.reservations.0 > 0 {
            self.counters.focuses_with_reservations += 1;
        }
        let reservations = u32::try_from(self.reservations.0).unwrap_or(u32::MAX);
        self.counters.maximum_reservations_focus =
            self.counters.maximum_reservations_focus.max(reservations);
    }
}

/// without the feature, the pass handles the batch just the same and keeps no counts.
#[cfg(not(feature = "count-reservations"))]
#[allow(clippy::unused_self)] // the signature is the same as with the feature; without it, no state is touched
impl ReaderLoop {
    pub(super) fn handle_events_measured(&mut self) -> Result<(), Box<dyn Error>> {
        self.handle_events().map(|_| ())
    }

    pub(super) fn note_reservations_second(&mut self, _reservations: usize) {}

    pub(super) fn close_measurement_focus(&mut self) {}
}
