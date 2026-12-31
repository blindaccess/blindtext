//! What the reader has of the service: its frames, its notice and its state.

use std::os::fd::{AsFd, BorrowedFd};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::{io, thread};

use super::conditions::{ReasonEndInput, StateInput};
use super::navigation;
use crate::EventWithCutoff;
use crate::exit_notice::NoticeOutput;
use concurrency::{Consumer, Reading};
use ffi_linux::Alarm;

pub(super) struct Shared {
    pub(super) stoppage: AtomicBool,
    pub(super) capture: navigation::CaptureRequests,
    pub(super) current_status: AtomicU8,
    pub(super) notice_stop: Alarm,
    pub(super) exit_notice: NoticeOutput,
}

impl Shared {
    pub(super) fn new() -> io::Result<Self> {
        Ok(Self {
            stoppage: AtomicBool::new(false),
            capture: navigation::CaptureRequests::default(),
            current_status: AtomicU8::new(0),
            notice_stop: Alarm::new().map_err(io::Error::from)?,
            exit_notice: NoticeOutput::new()?,
        })
    }

    pub(super) fn halt(&self) -> io::Result<()> {
        self.stoppage.store(true, Ordering::Release);
        self.notice_stop.wake().map_err(io::Error::from)
    }

    pub(super) fn current_status(&self) -> StateInput {
        match self.current_status.load(Ordering::Acquire) {
            0 => StateInput::Starting,
            1 => StateInput::Executing,
            source_code => StateInput::Complete(match source_code {
                2 => ReasonEndInput::Stop,
                3 => ReasonEndInput::QueueFull,
                4 => ReasonEndInput::ConsumerDisconnected,
                5 => ReasonEndInput::Monitor,
                6 => ReasonEndInput::WaitState,
                7 => ReasonEndInput::Notice,
                9 => ReasonEndInput::Repetition,
                _ => ReasonEndInput::Panic,
            }),
        }
    }
}

/// Only removes frames already cut. Consume the notice before draining until None or the end.
pub struct ClientInput<V, A> {
    pub(super) events: Consumer<EventWithCutoff<V, A>>,
    pub(super) shared_value: Arc<Shared>,
}

impl<V, A> ClientInput<V, A> {
    #[must_use]
    pub fn descriptor_notice(&self) -> BorrowedFd<'_> {
        self.shared_value.exit_notice.as_fd()
    }

    /// # Errors
    /// Propagates the descriptor read failure, without changing the pending frames.
    pub fn consume_notice(&self) -> io::Result<bool> {
        self.shared_value.exit_notice.consume()
    }

    /// Registers the thread to wake from its wait as soon as a frame is published: it serves
    /// whoever sleeps with `park` instead of watching the descriptor with `epoll`.
    pub fn register_consumer(&self, threadlet: thread::Thread) {
        self.shared_value.exit_notice.register_consumer(threadlet);
    }

    #[must_use]
    pub fn current_status(&self) -> StateInput {
        self.shared_value.current_status()
    }

    /// FIFO before terminal. None only indicates empty of a service that is still alive.
    /// # Errors
    /// After the published prefix, returns the terminal reason, also on later calls.
    pub fn next_event(&mut self) -> Result<Option<EventWithCutoff<V, A>>, ReasonEndInput> {
        match self.events.receive() {
            Reading::Element(input_event) => return Ok(Some(input_event)),
            Reading::Disconnected => {
                return Err(match self.current_status() {
                    StateInput::Complete(reason_code) => reason_code,
                    _ => ReasonEndInput::Panic,
                });
            }
            Reading::Blank => {}
        }
        if let StateInput::Complete(reason_code) = self.current_status() {
            // The terminal publication follows the last frame: reload the queue after Acquire.
            if let Reading::Element(input_event) = self.events.receive() {
                return Ok(Some(input_event));
            }
            return Err(reason_code);
        }
        Ok(None)
    }
}

impl<V, A> Drop for ClientInput<V, A> {
    fn drop(&mut self) {
        let _ = self.shared_value.halt();
    }
}
