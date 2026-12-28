//! The input service's published-frames notice.
//!
//! The always-on descriptor wakes whoever waits with `epoll`; also, if someone registered their
//! thread, each publication wakes it from its own wait (`park`). That is what lets a service that
//! sleeps in an accessibility event loop see the key at once, without waiting for its wait limit:
//! the character echo needs this to sound with the key.

use std::io;
use std::os::fd::{AsFd, BorrowedFd};
use std::sync::OnceLock;
use std::thread::Thread;

use ffi_linux::Alarm;

/// The published-frames notice: the descriptor that wakes whoever waits for it and, if one was
/// registered, the thread that also wakes from its own wait.
pub(crate) struct NoticeOutput {
    alarm: Alarm,
    consumer: OnceLock<Thread>,
}

impl NoticeOutput {
    pub(crate) fn new_item() -> io::Result<Self> {
        Ok(Self {
            alarm: Alarm::new_item().map_err(io::Error::from)?,
            consumer: OnceLock::new(),
        })
    }

    pub(crate) fn consume(&self) -> io::Result<bool> {
        self.alarm.consume().map_err(io::Error::from)
    }

    /// Signals the always-on descriptor and also wakes the registered thread, if there is one.
    pub(crate) fn wake(&self) -> io::Result<()> {
        self.wake_with(Thread::unpark)
    }

    // Signal the descriptor, and wake the registered thread in the given way.
    fn wake_with(&self, unpark: impl FnOnce(&Thread)) -> io::Result<()> {
        self.alarm.wake().map_err(io::Error::from)?;
        if let Some(threadlet) = self.consumer.get() {
            unpark(threadlet);
        }
        Ok(())
    }

    /// The thread waiting for frames wakes as soon as one is published.
    pub(crate) fn register_consumer(&self, threadlet: Thread) {
        let _ = self.consumer.set(threadlet);
    }
}

impl AsFd for NoticeOutput {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.alarm.as_fd()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use std::thread;

    use super::*;

    // Each notice signals the descriptor and wakes the registered thread, and no other one.
    #[test]
    fn notice_wakes_registered_thread_from_wait() {
        let notice = NoticeOutput::new_item().unwrap();
        let mut woken = Vec::new();
        notice.wake_with(|thread| woken.push(thread.id())).unwrap();
        assert!(notice.consume().unwrap() && woken.is_empty());
        notice.register_consumer(thread::current());
        notice.wake_with(|thread| woken.push(thread.id())).unwrap();
        assert!(notice.consume().unwrap());
        assert_eq!(woken, [thread::current().id()]);
    }
}
