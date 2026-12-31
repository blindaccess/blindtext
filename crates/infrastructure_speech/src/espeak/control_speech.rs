//! The cut from another thread.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::Thread;

use concurrency::MarkGeneration;
use thiserror::Error;

use super::{LIVE, Shared};

/// Independent cut control; it is created outside the input path.
#[derive(Clone)]
pub struct ControlSpeech {
    pub(super) shared_value: Arc<Shared>,
    pub(super) wake: Thread,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ErrorControlSpeech {
    #[error("voz.desconectado")]
    ClosedItem,
    #[error("voz.generacion_agotada")]
    GenerationExhausted,
}

impl ControlSpeech {
    /// Invalidates earlier work without calling c or waiting for the worker.
    /// # Errors
    /// Returns the worker's terminal close, or the terminal exhaustion of generations.
    pub fn cut_off(&self) -> Result<(), ErrorControlSpeech> {
        if self.shared_value.exhausted.load(Ordering::Acquire) {
            return Err(ErrorControlSpeech::GenerationExhausted);
        }
        if self.shared_value.close_out.load(Ordering::Acquire)
            || self.shared_value.current_status.load(Ordering::Acquire) != LIVE
        {
            return Err(ErrorControlSpeech::ClosedItem);
        }
        self.finish_progress(self.shared_value.epoch.move_ahead())
    }

    // Also centralizes the terminal failure: the last valid value stops being current.
    pub(super) fn finish_progress(
        &self,
        advance: Option<MarkGeneration>,
    ) -> Result<(), ErrorControlSpeech> {
        if advance.is_none() {
            self.shared_value.exhausted.store(true, Ordering::Release);
            self.wake.unpark();
            return Err(ErrorControlSpeech::GenerationExhausted);
        }
        self.wake.unpark();
        Ok(())
    }
}

impl application_layer::CutoffImmediate for ControlSpeech {
    type Error = ErrorControlSpeech;

    fn cut_off(&self) -> Result<(), Self::Error> {
        ControlSpeech::cut_off(self)
    }
}
