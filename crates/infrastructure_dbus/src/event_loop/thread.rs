//! The thread of the loop, to stop it and to join it.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::JoinHandle;

use super::{ErrorLoop, ReasonEnd};
use crate::loop_channels::Shared;

/// The loop thread: to stop and join it. Dropping it stops and joins it.
pub struct ThreadLoop {
    pub(super) threadlet: Option<JoinHandle<Result<ReasonEnd, ErrorLoop>>>,
    pub(super) shared_value: Arc<Shared>,
}

impl ThreadLoop {
    /// Asks the loop to finish, without waiting for it. Pending requests end with
    /// [`EndRequest::ClosedState`](crate::EndRequest::ClosedState). It works even if the order ring is full.
    ///
    /// # Errors
    /// System error when waking the loop.
    pub fn halt(&self) -> Result<(), ErrorLoop> {
        self.shared_value.halt.store(true, Ordering::SeqCst);
        Ok(self.shared_value.alarm_loop.wake()?)
    }

    /// Waits for the loop to finish and returns why. It does not stop it: for that, use
    /// [`halt`](Self::halt) or `ClientLoop::shut`.
    ///
    /// # Errors
    /// The error that ended the loop, or `ThreadFallen` if it panicked.
    pub fn wait_until_ready(mut self) -> Result<ReasonEnd, ErrorLoop> {
        match self.threadlet.take() {
            Some(threadlet) => threadlet.join().map_err(|_| ErrorLoop::ThreadFallen)?,
            None => Err(ErrorLoop::ClosedState),
        }
    }

    /// Stops the loop and waits for it.
    ///
    /// # Errors
    /// The ones of [`halt`](Self::halt) and [`wait_until_ready`](Self::wait_until_ready).
    pub fn stop_and_wait(self) -> Result<ReasonEnd, ErrorLoop> {
        self.halt()?;
        self.wait_until_ready()
    }
}

impl Drop for ThreadLoop {
    fn drop(&mut self) {
        if let Some(threadlet) = self.threadlet.take() {
            self.shared_value.halt.store(true, Ordering::SeqCst);
            let _ = self.shared_value.alarm_loop.wake();
            let _ = threadlet.join();
        }
    }
}
