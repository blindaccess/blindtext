//! audio ring space notice: wakes the writer only when it is waiting for room.
//!
//! without this, the thread writing the audio would have to poll the full ring every few
//! microseconds. with this it sleeps, and the audio callback wakes it:
//!
//! - when the producer fails to put a block in because the ring is full, it raises the flag
//!   "waiting for space" and retries once (so as not to lose a callback that consumed in between).
//!   if the retry gets in, it lowers the flag; if it is still full, the flag stays raised and the
//!   producer sleeps.
//! - after consuming, the callback checks the flag. if it is raised, it lowers it with a `swap` and
//!   calls `unpark` on the registered thread, once only. without the flag it does nothing: there is
//!   never an `unpark` per callback.
//!
//! invariant of the registered thread: it is stored in the processor with
//! [`ProcessorAudio::with_wake`] before handing it to the backend, and from then on only the
//! callback reads it. nobody changes it while the stream runs, so it needs no `Mutex` or atomic.
//! the callback does not reserve, does not take locks and does not write logs: it only does an
//! atomic read and, with the flag, a `swap` and an `unpark` (which at most is one `futex` call if
//! the thread was asleep).
//!
//! the same holds for the maximum lead (`ProducerAudio::with_lead_maximum`): the producer treats
//! it as a full ring. it writes the flag and then reads the counter of received blocks; the
//! callback increments that counter before checking the flag.
//!
//! memory order: the producer writes the flag and then reads the consumer's index; the callback
//! writes the consumer's index and then reads the flag. it is the pattern in which each side writes
//! and then reads what the other writes, which is only correct with a sequentially consistent
//! barrier between each write and its read: hence the two `fence`s.

use std::sync::atomic::{AtomicBool, Ordering, fence};
use std::thread::Thread;

use concurrency::ErrorSending;

use super::{ProcessingBlock, ProcessorAudio, ProducerAudio, SummaryAudio};

/// the flag "producer waits for space", shared between the producer and the callback.
#[derive(Default)]
pub(super) struct NoticeSpace {
    waiting: AtomicBool,
}

impl NoticeSpace {
    /// the flag, for the tests of other modules.
    #[cfg(test)]
    pub(super) fn waiting(&self) -> bool {
        self.waiting.load(Ordering::Relaxed)
    }

    /// the producer could not write: it notes that it is waiting for room.
    fn bring_up(&self) {
        self.waiting.store(true, Ordering::Relaxed);
        fence(Ordering::SeqCst);
    }

    /// the producer got room: it is no longer waiting.
    fn decrease(&self) {
        self.waiting.store(false, Ordering::Relaxed);
    }

    /// the callback has just consumed: `true` only once for each time it was raised.
    fn record(&self) -> bool {
        fence(Ordering::SeqCst);
        self.waiting.load(Ordering::Relaxed) && self.waiting.swap(false, Ordering::Relaxed)
    }
}

impl<const N: usize> ProducerAudio<N> {
    /// `true` if the maximum lead allows writing another current block. if the lead is full, it
    /// raises the space flag and looks once more (the callback may have withdrawn a block in
    /// between): if it is still full, it leaves the flag raised so the callback wakes the writer;
    /// if there is room, it lowers it.
    pub(super) fn there_is_lead_free(&self) -> bool {
        let current_status = &self.control.0;
        if !self
            .lead
            .complete_item(current_status.incoming.load(Ordering::Acquire))
        {
            return true;
        }
        current_status.space.bring_up();
        if self
            .lead
            .complete_item(current_status.incoming.load(Ordering::Acquire))
        {
            return false;
        }
        current_status.space.decrease();
        true
    }

    /// sends a block. if the ring is full, it raises the space flag and retries once; if the retry
    /// gets in, it lowers the flag, and if not, it leaves the flag raised so the callback wakes the
    /// writer.
    pub(super) fn send_block(
        &mut self,
        block_segment: ProcessingBlock<N>,
    ) -> Result<(), ErrorSending<ProcessingBlock<N>>> {
        match self.producer.transmit_message(block_segment) {
            Err(ErrorSending::Filled(returned)) => {
                self.control.0.space.bring_up();
                let retry = self.producer.transmit_message(returned);
                if retry.is_ok() {
                    self.control.0.space.decrease();
                }
                retry
            }
            other_item => other_item,
        }
    }
}

impl<const N: usize> ProcessorAudio<N> {
    /// registers the thread the callback wakes when the producer was waiting for space. it goes
    /// before handing the processor to the backend: afterwards it cannot be changed.
    #[must_use]
    pub fn with_wake(mut self, threadlet: Thread) -> Self {
        self.wake = Some(threadlet);
        self
    }

    /// what the callback does: fills the output and, if the producer was waiting for space, wakes
    /// it.
    pub fn process_and_notify(&mut self, output_result: &mut [f32]) -> SummaryAudio {
        self.process_and(output_result, wake)
    }

    /// The generation that the last call served.
    #[must_use]
    pub const fn generation(&self) -> Option<concurrency::MarkGeneration> {
        self.observed
    }

    /// the same, with what to do to the waiting thread.
    fn process_and(
        &mut self,
        output_result: &mut [f32],
        notify: impl FnOnce(&Thread),
    ) -> SummaryAudio {
        let summary = self.execute_processing(output_result);
        if self.control.0.space.record()
            && let Some(threadlet) = &self.wake
        {
            notify(threadlet);
        }
        summary
    }
}

// Wake the writer. The tests also want to know whom this thread has woken.
fn wake(writer: &Thread) {
    #[cfg(test)]
    test_suite::WOKEN.set(Some(writer.id()));
    writer.unpark();
}

#[cfg(test)]
mod test_suite;
