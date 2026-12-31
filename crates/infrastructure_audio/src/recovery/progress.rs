//! What a stream that sounded changes in its recovery.

use std::time::Instant;

use ffi_pipewire::{ProcessAudio, StateOutput};

use super::{OutputRecoverable, Pane};

impl<P: ProcessAudio> OutputRecoverable<P> {
    // What sounded ends the episode, also between two polls, and the next loss has its own budget. An
    // attempt goes on until its stream says what became of it, whatever it has already given.
    pub(super) fn observe_progress(
        &mut self,
        current_status: StateOutput,
        provided: u64,
        currently: Instant,
    ) {
        if provided > 0 && current_status != StateOutput::Connecting {
            self.failures_without_progress = 0;
            self.pane = Pane::new(currently, self.policy).ok();
        }
    }
}
