//! Reads the layout of the keyboard again without stopping the keys.

use std::io;
use std::os::fd::{AsFd, BorrowedFd};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread::Builder;

use ffi_linux::Alarm;

/// The layout is read again by another thread, because the server may take its time and the keys
/// cannot wait.
pub(super) struct Refresh {
    ready: Arc<Alarm>,
    answer: Option<Receiver<io::Result<Vec<u8>>>>,
    /// There was another change after the question.
    is_old: bool,
}

impl Refresh {
    pub(super) fn new() -> io::Result<Self> {
        Ok(Self {
            ready: Arc::new(Alarm::new_item()?),
            answer: None,
            is_old: false,
        })
    }

    /// What tells that there is an answer.
    pub(super) fn descriptor(&self) -> BorrowedFd<'_> {
        self.ready.as_fd()
    }

    /// Asks once for all the changes that come together.
    pub(super) fn start(&mut self, read: impl FnOnce() -> io::Result<Vec<u8>> + Send + 'static) {
        if self.answer.is_some() {
            self.is_old = true;
            return;
        }
        let (sender, answer) = channel();
        let ready = Arc::clone(&self.ready);
        let thread = Builder::new().name("layout".to_owned()).spawn(move || {
            let _ = sender.send(read());
            let _ = ready.wake();
        });
        self.answer = thread.is_ok().then_some(answer);
    }

    /// The answer, once it came, and whether the layout has changed again meanwhile.
    pub(super) fn finish(&mut self) -> Option<(io::Result<Vec<u8>>, bool)> {
        let _ = self.ready.consume();
        let layout = match self.answer.as_ref()?.try_recv() {
            Ok(layout) => layout,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(io::Error::other("layout.unanswered")),
        };
        self.answer = None;
        Some((layout, std::mem::take(&mut self.is_old)))
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use ffi_linux::{InterestSocket, wait_socket};

    use super::*;

    // The changes that come while the layout is read are answered with one more question.
    #[test]
    fn a_layout_is_read_without_waiting_for_it() {
        let mut refresh = Refresh::new().unwrap();
        let (go, wait) = channel::<()>();
        refresh.start(move || {
            let _ = wait.recv();
            Ok(b"first".to_vec())
        });
        assert!(refresh.finish().is_none());
        refresh.start(|| unreachable!("there is a question already"));
        go.send(()).unwrap();
        // the reader looks for the answer only when it is told that there is one
        let limit = Instant::now() + Duration::from_secs(5);
        wait_socket(refresh.descriptor(), InterestSocket::Reading, limit).unwrap();
        let (layout, is_old) = refresh.finish().unwrap();
        assert!(layout.unwrap() == b"first" && is_old);
        assert!(refresh.finish().is_none() && refresh.answer.is_none());
    }
}
