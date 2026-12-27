//! What the reader asks of the keyboard while it runs.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};

use domain::{KEY_SAY_ALL, OperatingMode};

use crate::keyboard::EventKeyboard;
use crate::reader_grabs::KEYPAD_INSERT;
use crate::repetition::Repeater;
use crate::service::{ClientInput, Shared};

// Keep the underlying web mode while one key belongs to the application.
#[derive(Default)]
pub(in crate::service) struct CaptureRequests {
    pub(in crate::service) requested: AtomicBool,
    pub(in crate::service) active: AtomicBool,
    pub(in crate::service) bypass: AtomicBool,
    pub(in crate::service) ready: AtomicBool,
    /// The arrows with the reader key go through the cells of a table.
    pub(in crate::service) table_arrows: AtomicBool,
}

impl CaptureRequests {
    // Restore the current table after the first non-modifier press.
    pub(in crate::service) fn observe(&self, mode: OperatingMode, event: EventKeyboard) {
        if mode == OperatingMode::PassThrough
            && event.pressed_key()
            && !crate::input_cutoff::is_modifier(event.symbol)
            && event.symbol != 0xFF63
            && event.symbol != KEYPAD_INSERT
        {
            self.ready.store(false, Ordering::Release);
            self.bypass.store(false, Ordering::Release);
        }
    }

    // Tell whether a key goes on while it is held. Only in a table the one of "say all" does.
    pub(in crate::service) fn repeats(&self, symbol: u32, alone: bool) -> bool {
        alone || symbol != KEY_SAY_ALL || self.table_arrows.load(Ordering::Acquire)
    }

    // Give temporary pass-through priority over web navigation.
    pub(in crate::service) fn mode(&self) -> OperatingMode {
        if self.bypass.load(Ordering::Acquire) {
            OperatingMode::PassThrough
        } else if self.requested.load(Ordering::Acquire) {
            OperatingMode::Navigation
        } else {
            OperatingMode::Focus
        }
    }
}

impl Shared {
    // Tell whether a held key that the reader repeats by itself goes on.
    pub(in crate::service) fn goes_on(&self, event: EventKeyboard, repeater: &Repeater) -> bool {
        self.capture.repeats(event.symbol, repeater.is_alone())
    }
}

impl<V, A> ClientInput<V, A> {
    /// Requests the table for the web cursor or returns the keys to the application.
    ///
    /// # Errors
    /// Could not wake the input thread.
    pub fn request_web_navigation(&self, active: bool) -> io::Result<()> {
        let requested = &self.shared_value.capture.requested;
        if requested.load(Ordering::Relaxed) != active {
            requested.store(active, Ordering::Release);
            self.shared_value
                .notice_stop
                .wake()
                .map_err(io::Error::from)?;
        }
        Ok(())
    }

    /// Tells whether the arrows go through a table, where a held one goes on.
    pub fn follow_table(&self, active: bool) {
        let arrows = &self.shared_value.capture.table_arrows;
        arrows.store(active, Ordering::Release);
    }

    /// Release the grabs until the next ordinary key press.
    ///
    /// # Errors
    /// The input worker could not be woken.
    pub fn pass_next_key(&self) -> io::Result<()> {
        self.shared_value
            .capture
            .bypass
            .store(true, Ordering::Release);
        self.shared_value
            .notice_stop
            .wake()
            .map_err(io::Error::from)
    }

    /// Consume the compositor confirmation once.
    #[must_use]
    pub fn take_pass_confirmation(&self) -> bool {
        let ready = &self.shared_value.capture.ready;
        ready.load(Ordering::Acquire) && ready.swap(false, Ordering::AcqRel)
    }

    /// Last state confirmed by the compositor.
    #[must_use]
    pub fn web_navigation_active(&self) -> bool {
        self.shared_value.capture.active.load(Ordering::Acquire)
    }
}
