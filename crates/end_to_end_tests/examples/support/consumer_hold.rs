//! Keeps the audio callback from consuming until the test has done its cut.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// The hold that the control thread sets, and the callbacks that obeyed it.
#[derive(Default)]
pub(crate) struct ConsumerHold {
    held: AtomicBool,
    silent: AtomicU64,
}

impl ConsumerHold {
    /// Asks for silence, and gives how many callbacks had obeyed before.
    pub(crate) fn hold(&self) -> u64 {
        let before = self.silent.load(Ordering::Acquire);
        self.held.store(true, Ordering::Release);
        before
    }

    /// Lets the callback consume again.
    pub(crate) fn release(&self) {
        self.held.store(false, Ordering::Release);
    }

    /// Whether a callback obeyed the hold after it was asked.
    pub(crate) fn is_confirmed(&self, before: u64) -> bool {
        self.silent.load(Ordering::Acquire) > before
    }

    /// Called by the callback: whether it must give silence without consuming, which it counts.
    pub(crate) fn keeps_silent(&self) -> bool {
        let held = self.held.load(Ordering::Acquire);
        if held {
            self.silent.fetch_add(1, Ordering::Release);
        }
        held
    }
}
