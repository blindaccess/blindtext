//! Keeps the partial block and publishes a single end for a whole order.

use std::time::Duration;

use concurrency::Producer;

use crate::espeak::dump_data::Dump;
use crate::espeak::hours::Milestone;
use crate::trim_final::{StepFinal, TrimSilenceFinal};
use crate::trim_silence::TrimSilenceInitial;

use super::{MessageText, OrderText, ProcessingBlock, SIZE_BLOCK, Shared, send_pcm};

pub(super) struct OutputSynthesis<'a> {
    order: &'a OrderText,
    pcm: &'a mut Producer<MessageText>,
    shared_value: &'a Shared,
    deadline: Duration,
    block_segment: ProcessingBlock,
    stopped: bool,
    /// State of the initial-silence trimming for this order: it is born with the order, so a new
    /// order searches again.
    clipping: TrimSilenceInitial,
    /// State of the trailing-silence trimming for this order.
    trim_final: TrimSilenceFinal,
    /// The first sample with signal has not yet been written: its time still needs noting.
    first_element: bool,
    /// Diagnostic PCM dump, if requested.
    dump_data: Option<&'a mut Dump>,
}

impl<'a> OutputSynthesis<'a> {
    pub(super) fn new_instance(
        order: &'a OrderText,
        pcm: &'a mut Producer<MessageText>,
        shared_value: &'a Shared,
        deadline: Duration,
        dump_data: Option<&'a mut Dump>,
    ) -> Self {
        Self {
            order,
            pcm,
            shared_value,
            deadline,
            block_segment: block_empty(order),
            stopped: false,
            clipping: TrimSilenceInitial::inactive(),
            trim_final: TrimSilenceFinal::inactive(),
            first_element: true,
            dump_data,
        }
    }

    /// The initial-silence trimming policy for this order; without it nothing is omitted.
    pub(super) fn with_trim(mut self, clipping: TrimSilenceInitial) -> Self {
        self.clipping = clipping;
        self
    }

    /// The trailing-silence trimming policy for this order; without it nothing is omitted.
    pub(super) fn with_trim_final(mut self, trim_final: TrimSilenceFinal) -> Self {
        self.trim_final = trim_final;
        self
    }

    pub(super) fn shared_value(&self) -> &'a Shared {
        self.shared_value
    }

    pub(super) fn receive(&mut self, samples: &[i16]) -> bool {
        if self.stopped || !self.current_state() {
            return false;
        }
        for demonstration in self.clipping.crop(samples) {
            match self.trim_final.receive(*demonstration) {
                StepFinal::Retain => {}
                StepFinal::Store => {
                    if !self.author(*demonstration) {
                        return false;
                    }
                }
                StepFinal::ReleaseKey => {
                    let pending_items = self.trim_final.take_pending();
                    for _ in 0..pending_items {
                        if !self.author(0) {
                            return false;
                        }
                    }
                    if !self.author(*demonstration) {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// Copies a voice sample into the block and publishes it when full. The order's first sample
    /// with signal notes its time for the worker's report.
    fn author(&mut self, demonstration: i16) -> bool {
        if self.first_element && demonstration != 0 {
            self.first_element = false;
            self.shared_value
                .note_time(self.order.id, Milestone::FirstPcm);
        }
        self.block_segment.samples[self.block_segment.sequence_length] =
            f32::from(demonstration) / 32768.0;
        self.block_segment.sequence_length += 1;
        if self.block_segment.sequence_length == SIZE_BLOCK {
            return self.empty_block();
        }
        true
    }

    pub(super) fn finalize(mut self) -> bool {
        if self.stopped || !self.current_state() {
            return false;
        }
        for _ in 0..self.trim_final.pause_final() {
            if !self.author(0) {
                return false;
            }
        }
        if self.block_segment.sequence_length > 0 && !self.empty_block() {
            return false;
        }
        self.transmit_message(MessageText::End(self.order.id, self.order.epoch))
    }

    fn current_state(&self) -> bool {
        self.shared_value.current_state(self.order.epoch)
            && !self.shared_value.cancelled_request(self.order.id)
            && !self.shared_value.discarded(self.order.id)
    }

    fn empty_block(&mut self) -> bool {
        let block_segment = std::mem::replace(&mut self.block_segment, block_empty(self.order));
        let in_zero = block_segment.samples[..block_segment.sequence_length]
            .iter()
            .all(|demonstration| demonstration.to_bits().trailing_zeros() >= 31);
        let dumped = self.dump_data.is_some().then(|| block_segment.clone());
        let is_published = self.transmit_message(MessageText::Pcm(block_segment));
        if is_published {
            self.shared_value.note_block(in_zero);
        }
        // The dump only has what the reader could hear.
        if is_published && let Some((dump_data, block)) = self.dump_data.as_deref_mut().zip(dumped)
        {
            dump_data.push_block(block.id, &block.samples[..block.sequence_length]);
        }
        is_published
    }

    fn transmit_message(&mut self, correspondence: MessageText) -> bool {
        let delivered_message = send_pcm(
            self.pcm,
            correspondence,
            (self.order.id, self.order.epoch),
            self.shared_value,
            self.deadline,
        );
        self.stopped |= !delivered_message;
        if delivered_message {
            self.shared_value.consumer.wake();
        }
        delivered_message
    }
}

fn block_empty(order: &OrderText) -> ProcessingBlock {
    ProcessingBlock {
        id: order.id,
        epoch: order.epoch,
        samples: [0.0; SIZE_BLOCK],
        sequence_length: 0,
    }
}

#[cfg(test)]
#[path = "output_synthesis/tests_trim.rs"]
mod tests_trim;
