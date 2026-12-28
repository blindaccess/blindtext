//! The engine's control clone, to cut or adjust from another thread.

use std::sync::Arc;

use super::{ControlSpeech, Espeak};

impl Espeak {
    /// Clone for control from another thread; create and destroy outside input.
    #[must_use]
    pub fn control(&self) -> ControlSpeech {
        ControlSpeech {
            shared_value: Arc::clone(&self.shared_value),
            wake: self.wake.clone(),
        }
    }
}

impl Espeak {
    /// Whether the worker dropped this announcement for lack of room; reading it is not needed.
    #[doc(hidden)]
    #[must_use]
    pub fn dropped_announcement(&self, id: u64) -> bool {
        self.shared_value.discarded(id)
    }
}
