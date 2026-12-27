//! Cuts Daniela's work from any thread.

use std::sync::{Arc, OnceLock};
use std::thread::Thread;

use concurrency::CounterGeneration;

use super::ErrorPiperEngine;

/// The cut shared with the loop: advancing the generation invalidates what is pending.
#[derive(Clone)]
pub struct ControlPiper {
    pub(super) generations: Arc<CounterGeneration>,
    pub(super) hints: Arc<CounterGeneration>,
    pub(super) canceller: Arc<Cancellers>,
}

/// The threads that stop an inference: one for each device, because the processor takes the
/// place of a card that fails.
#[derive(Default)]
pub struct Cancellers([OnceLock<Thread>; 2]);

impl Cancellers {
    pub(super) fn add(&self, mut thread: Thread) {
        for place in &self.0 {
            match place.set(thread) {
                Ok(()) => return,
                Err(taken) => thread = taken,
            }
        }
    }

    pub(super) fn wake(&self) {
        self.0
            .iter()
            .filter_map(OnceLock::get)
            .for_each(Thread::unpark);
    }
}

impl ControlPiper {
    /// A new cut: what was in progress stops being valid in the next chunk.
    ///
    /// # Errors
    /// Never fails; shares the signature with eSpeak's control.
    pub fn cut_off(&self) -> Result<(), ErrorPiperEngine> {
        let mark = self.generations.current_item();
        let _ = self.generations.advance_from(mark);
        drop_hint(&self.hints, &self.canceller);
        Ok(())
    }
}

/// Invalidates the phrase in advance and wakes the thread that stops its inference.
pub(super) fn drop_hint(hints: &CounterGeneration, canceller: &Cancellers) {
    let _ = hints.advance_from(hints.current_item());
    canceller.wake();
}
