//! Start the connection loop and synchronize epoll initialization.

use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Instant;

use super::{ErrorLoop, LoopDbus, ThreadLoop};
use crate::MessageText;

// Keep the thread name used by the existing diagnostics.
const NAME_THREAD: &str = "hilo_bus";

impl LoopDbus {
    // Start the configured socket loop and wait for its epoll setup.
    pub(super) fn start<F, G>(self, mut signals: F, mut guard: G) -> Result<ThreadLoop, ErrorLoop>
    where
        F: FnMut(&MessageText<'_>) + Send + 'static,
        G: FnMut() -> (Option<Instant>, bool) + Send + 'static,
    {
        let shared_value = Arc::clone(&self.shared_value);
        let (notice, wait_notice) = mpsc::sync_channel(1);
        let threadlet = thread::Builder::new()
            .name(NAME_THREAD.to_owned())
            .spawn(move || self.execute_notifying(Some(&notice), &mut signals, &mut guard))
            .map_err(ErrorLoop::Platform)?;
        let threadlet = ThreadLoop {
            threadlet: Some(threadlet),
            shared_value,
        };
        // Check epoll setup before returning the worker.
        match wait_notice.recv() {
            Ok(Ok(())) => Ok(threadlet),
            Ok(Err(errno)) => Err(threadlet
                .wait_until_ready()
                .err()
                .unwrap_or_else(|| errno.into())),
            Err(_) => Err(threadlet
                .wait_until_ready()
                .err()
                .unwrap_or(ErrorLoop::ThreadFallen)),
        }
    }
}
