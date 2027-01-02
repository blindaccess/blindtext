//! Daniela frame transport with a sample limit, including partial frames.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use concurrency::{Consumer, ErrorCreationRing, ErrorSending, MarkGeneration, Producer, Reading};

use super::ErrorPiperEngine;
use super::replacement::Replaced;
use crate::piper::SAMPLES_PER_FRAME;

#[cfg(test)]
mod test_suite;

const PCM_SAMPLES: usize = 65_536;
const PCM_FRAMES: usize = PCM_SAMPLES / SAMPLES_PER_FRAME;

#[derive(Clone, Copy)]
pub(super) struct BlockPcm {
    pub(super) samples: [f32; SAMPLES_PER_FRAME],
    pub(super) mark: MarkGeneration,
    pub(super) startup_state: Option<u64>,
}

// The PCM travels inline so the fast path does not allocate.
#[allow(clippy::large_enum_variant)]
pub(super) enum MessagePcm {
    ProcessingBlock(BlockPcm),
    Failure {
        mark: MarkGeneration,
        error: ErrorPiperEngine,
    },
}

impl MessagePcm {
    fn mark(&self) -> MarkGeneration {
        match self {
            Self::ProcessingBlock(block_segment) => block_segment.mark,
            Self::Failure { mark, .. } => *mark,
        }
    }

    // The number of an order, which only its first message has.
    const fn order(&self) -> Option<u64> {
        match self {
            Self::ProcessingBlock(block_segment) => block_segment.startup_state,
            Self::Failure { error, .. } => match error {
                ErrorPiperEngine::AnnouncementFailed { id, .. } => Some(*id),
                _ => None,
            },
        }
    }
}

/// Failures that may wait to be told when a notice comes. None of them can be left before the audio, or the
/// notice would not know what sounds next, so with more than these it has to wait until somebody reads.
const MOST_FAILURES: usize = 2 * PCM_FRAMES;
/// A notice may still set aside all the messages that the ring holds at once.
const ROOM_FOR_FAILURES: usize = MOST_FAILURES + PCM_FRAMES;

#[derive(Default)]
struct ConsumptionPcm {
    samples: AtomicU64,
    wait_period: AtomicBool,
}

pub(super) struct WriterPcm {
    ring: Producer<MessagePcm>,
    consumption: Arc<ConsumptionPcm>,
    written_records: u64,
    start_generation: Option<(MarkGeneration, u64)>,
}

impl WriterPcm {
    pub(super) fn transmit_message(
        &mut self,
        block_segment: &BlockPcm,
    ) -> Result<(), ErrorSending<()>> {
        // A frame that the reader removed from the ring still occupies what is left to copy.
        let pending_items = self.total_pending();
        if pending_items > (PCM_SAMPLES - SAMPLES_PER_FRAME) as u64 {
            return if self.ring.consumer_closed() {
                Err(ErrorSending::ConsumerClosed(()))
            } else {
                Err(ErrorSending::Filled(()))
            };
        }
        let mark = block_segment.mark;
        self.ring
            .transmit_message(MessagePcm::ProcessingBlock(*block_segment))
            .map_err(|error| match error {
                ErrorSending::Filled(_) => ErrorSending::Filled(()),
                ErrorSending::ConsumerClosed(_) => ErrorSending::ConsumerClosed(()),
            })?;
        if !self
            .start_generation
            .is_some_and(|(previous, _)| previous == mark)
        {
            self.start_generation = Some((mark, self.written_records));
        }
        self.written_records = self.written_records.wrapping_add(SAMPLES_PER_FRAME as u64);
        Ok(())
    }

    #[allow(clippy::result_large_err)]
    pub(super) fn send_failure(
        &mut self,
        failure: MessagePcm,
    ) -> Result<(), ErrorSending<MessagePcm>> {
        self.ring.transmit_message(failure)
    }

    pub(super) const fn written_records(&self) -> u64 {
        self.written_records
    }

    pub(super) fn announce_wait(&self, wait_period: bool) {
        self.consumption
            .wait_period
            .store(wait_period, Ordering::Release);
    }

    fn total_pending(&self) -> u64 {
        self.written_records
            .wrapping_sub(self.consumption.samples.load(Ordering::Acquire))
    }

    pub(super) fn pending_items(&self, mark: MarkGeneration) -> u64 {
        // When the generation changes, any old PCM still left precedes the new one.
        match self.start_generation {
            Some((counted, startup_state)) if counted == mark => self
                .total_pending()
                .min(self.written_records.wrapping_sub(startup_state)),
            _ => 0,
        }
    }
}

pub(super) struct ReaderPcm {
    ring: Consumer<MessagePcm>,
    consumption: Arc<ConsumptionPcm>,
    pub(super) replaced: Arc<Replaced>,
    /// The order of the messages that are arriving.
    order: u64,
    front: Option<MessagePcm>,
    /// Failures that came before the next audio, which are still to be told.
    failures: VecDeque<(MarkGeneration, ErrorPiperEngine)>,
    from: usize,
    startup_state: Option<u64>,
    separate: bool,
    /// The writer has ended and nothing else will come.
    closed: bool,
}

impl ReaderPcm {
    /// Includes the frame removed halfway and, until drained, the frames of an old generation.
    pub(super) fn has_pending_items(&self) -> bool {
        self.front.is_some() || !self.failures.is_empty() || self.ring.there_is_pending()
    }

    pub(super) fn writer_wait(&self) -> bool {
        self.consumption.wait_period.load(Ordering::Acquire)
    }

    pub(super) fn take_start(&mut self) -> Option<u64> {
        std::mem::take(&mut self.startup_state)
    }

    pub(super) fn discard_obsolete(&mut self, current_state: MarkGeneration) {
        self.startup_state = None;
        self.leave_cut_failures(current_state);
        self.search_current(current_state);
    }

    /// The order whose audio comes next, if there is any. A failure before it has no sound, so it does
    /// not take its place.
    pub(super) fn front_order(&mut self, current_state: MarkGeneration) -> Option<u64> {
        self.search_current(current_state);
        while let Some(MessagePcm::Failure { mark, error }) = self
            .front
            .take_if(|message| matches!(message, MessagePcm::Failure { .. }))
        {
            self.failures.push_back((mark, error));
            self.search_current(current_state);
        }
        let is_audio = matches!(self.front, Some(MessagePcm::ProcessingBlock(_)));
        is_audio.then_some(self.order)
    }

    // The first failure that waited, if nothing has cut it.
    fn take_failure(&mut self, current_state: MarkGeneration) -> Option<ErrorPiperEngine> {
        self.leave_cut_failures(current_state);
        self.failures.pop_front().map(|(_, error)| error)
    }

    // Forget the failures of before a cut. They come in order, so the first one of now is the end of them.
    fn leave_cut_failures(&mut self, current_state: MarkGeneration) {
        while self
            .failures
            .pop_front_if(|(mark, _)| *mark != current_state)
            .is_some()
        {}
    }

    /// Whether another notice can look for the audio behind the failures that still wait.
    pub(super) fn has_room_for_notice(&self) -> bool {
        self.failures.len() <= MOST_FAILURES
    }

    pub(super) fn separate_commands(&mut self, separate: bool) {
        self.separate = separate;
    }

    pub(super) fn read_from(
        &mut self,
        destination: &mut [f32],
        current_state: MarkGeneration,
    ) -> Result<usize, ErrorPiperEngine> {
        if let Some(error) = self.take_failure(current_state) {
            return Err(error);
        }
        let mut copied_items = 0;
        while copied_items < destination.len() {
            self.search_current(current_state);
            match self.front.as_ref() {
                Some(MessagePcm::ProcessingBlock(_)) => {
                    let Some(quantity) = self.copy_block(destination, copied_items) else {
                        break;
                    };
                    copied_items += quantity;
                }
                Some(MessagePcm::Failure { .. }) if copied_items > 0 => break,
                Some(MessagePcm::Failure { .. }) => {
                    if let Some(MessagePcm::Failure { error, .. }) = self.front.take() {
                        return Err(error);
                    }
                }
                None => break,
            }
        }
        if copied_items == 0 && self.closed {
            return Err(ErrorPiperEngine::WorkerGone);
        }
        Ok(copied_items)
    }

    /// Copies the current block or stops reading upon another order.
    fn copy_block(&mut self, destination: &mut [f32], copied_items: usize) -> Option<usize> {
        let Some(MessagePcm::ProcessingBlock(block_segment)) = self.front.as_ref() else {
            return None;
        };
        if self.separate
            && self.from == 0
            && block_segment.startup_state.is_some()
            && copied_items > 0
        {
            return None;
        }
        let leftovers_state = &block_segment.samples[self.from..];
        let quantity = leftovers_state.len().min(destination.len() - copied_items);
        destination[copied_items..copied_items + quantity]
            .copy_from_slice(&leftovers_state[..quantity]);
        if self.from == 0 && quantity > 0 && block_segment.startup_state.is_some() {
            self.startup_state = block_segment.startup_state;
        }
        self.consume(quantity);
        Some(quantity)
    }

    fn search_current(&mut self, current_state: MarkGeneration) {
        loop {
            if self.front.is_none() {
                match self.ring.receive() {
                    Reading::Element(correspondence) => {
                        self.order = correspondence.order().unwrap_or(self.order);
                        self.front = Some(correspondence);
                    }
                    Reading::Blank => return,
                    Reading::Disconnected => {
                        self.closed = true;
                        return;
                    }
                }
            }
            let wanted = !self.replaced.drops(self.order);
            if self
                .front
                .as_ref()
                .is_some_and(|correspondence| wanted && correspondence.mark() == current_state)
            {
                return;
            }
            match self.front.as_ref() {
                Some(MessagePcm::ProcessingBlock(_)) => {
                    self.consume(SAMPLES_PER_FRAME - self.from);
                }
                Some(MessagePcm::Failure { .. }) => self.front = None,
                None => return,
            }
        }
    }

    fn consume(&mut self, quantity: usize) {
        self.from += quantity;
        if self.from == SAMPLES_PER_FRAME {
            self.front = None;
            self.from = 0;
        }
        let read_items = self
            .consumption
            .samples
            .load(Ordering::Relaxed)
            .wrapping_add(quantity as u64);
        self.consumption
            .samples
            .store(read_items, Ordering::Release);
    }
}

pub(super) fn create_pcm() -> Result<(WriterPcm, ReaderPcm), ErrorCreationRing> {
    let (write_operation, reading) = concurrency::create_ring(PCM_FRAMES)?;
    let consumption = Arc::new(ConsumptionPcm::default());
    Ok((
        WriterPcm {
            ring: write_operation,
            consumption: Arc::clone(&consumption),
            written_records: 0,
            start_generation: None,
        },
        ReaderPcm {
            ring: reading,
            consumption,
            replaced: Arc::default(),
            order: 0,
            front: None,
            failures: VecDeque::with_capacity(ROOM_FOR_FAILURES),
            from: 0,
            startup_state: None,
            separate: false,
            closed: false,
        },
    ))
}
