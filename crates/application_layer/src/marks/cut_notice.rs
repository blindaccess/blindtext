//! The cut of a key, as the audio callback learns of it.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use concurrency::{MarkGeneration, MarkSlot};

/// The pending cut, so the callback can mark its first frame.
#[derive(Default)]
pub struct NoticeCutoff {
    pending: AtomicU32,
    /// The generation that the cut has raised.
    raised: MarkSlot,
}

impl NoticeCutoff {
    /// The notice shared between the input thread and the callback.
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// The thread of the keyboard has cut with this cause, and raised this generation.
    pub fn announce(&self, cause: u32, generation: MarkGeneration) {
        self.raised.put(generation);
        self.pending.store(cause, Ordering::Release);
    }

    /// The pending cut, once the callback has reached its generation.
    #[must_use]
    pub fn reached_by(&self, generation: MarkGeneration) -> Option<u32> {
        let cause = self.pending.load(Ordering::Acquire);
        (cause != 0 && self.raised.is_reached_by(generation)).then_some(cause)
    }

    /// The callback has marked this cut. One that was announced meanwhile still waits.
    pub fn settle(&self, cause: u32) {
        let _ = self
            .pending
            .compare_exchange(cause, 0, Ordering::AcqRel, Ordering::Relaxed);
    }
}
