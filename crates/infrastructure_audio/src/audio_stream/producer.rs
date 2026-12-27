//! the writing end: chops the samples into blocks with their generation's mark and sends them to
//! the ring, without exceeding the maximum lead over the callback.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use application_layer::AudioOutput;
use concurrency::{ErrorSending, MarkGeneration, Producer, ProgressGeneration};

use super::lead::Lead;
use super::{ControlAudio, ErrorStreamAudio, MarkAudio, ProcessingBlock};

/// single producer; each job must explicitly bind its generation.
///
/// with [`ProductorAudio::con_adelanto_maximo`] it never writes more current audio than that limit
/// ahead of the callback: `escribir` accepts a prefix (or nothing) and the caller waits for the
/// callback's notice, as when the ring is full.
pub struct ProducerAudio<const N: usize> {
    pub(super) control: ControlAudio,
    pub(super) producer: Producer<ProcessingBlock<N>>,
    generation: Option<MarkGeneration>,
    pub(super) lead: Lead,
}

/// what happened when trying to write a block.
enum Step {
    /// a block with this number of samples entered.
    Written(usize),
    /// no room (ring full or lead complete): the caller waits for the callback.
    WithoutPlace,
    /// the write cannot continue.
    Failure(ErrorStreamAudio),
}

impl<const N: usize> ProducerAudio<N> {
    pub(super) fn new_item(control: ControlAudio, producer: Producer<ProcessingBlock<N>>) -> Self {
        Self {
            control,
            producer,
            generation: None,
            lead: Lead::default(),
        }
    }

    /// limits the current audio that may be ahead of the callback to these samples (rounded up to
    /// whole blocks). it is set before writing. it should be a bit more than two graph cycles,
    /// measured in samples of this stream, and less than half the ring capacity, so that after a
    /// cut both the old (obsolete) phrase and the new one fit.
    ///
    /// # Errors
    /// returns an error if the lead is zero.
    pub fn with_lead_maximum(mut self, samples: usize) -> Result<Self, ErrorStreamAudio> {
        if samples == 0 {
            return Err(ErrorStreamAudio::LeadInvalid);
        }
        self.lead.bound(samples.div_ceil(N));
        Ok(self)
    }

    /// binds the next job to a current mark of the same stream and session.
    ///
    /// # Errors
    /// returns an error if the mark is no longer current or the stream was exhausted.
    pub fn prepare_generation(&mut self, mark: &MarkAudio) -> Result<(), ErrorStreamAudio> {
        let Some(current_item) = self.control.generation_current() else {
            return Err(ErrorStreamAudio::GenerationExhausted);
        };
        if !Arc::ptr_eq(&self.control.0, &mark.current_status) || current_item != mark.generation {
            return Err(ErrorStreamAudio::GenerationObsolete);
        }
        if self.generation != Some(mark.generation) {
            // everything sent so far belongs to an old generation
            self.lead.new_generation();
        }
        self.generation = Some(mark.generation);
        Ok(())
    }

    /// declares that the current phrase has no more samples to write. from then on the callback's
    /// silence is its natural end and not an underrun. it is called by whoever writes when
    /// synthesis has finished and nothing is pending; a cut does it by itself, and a later write
    /// marks the phrase as pending again.
    pub fn finish_phrase(&mut self) {
        self.control
            .0
            .phrase_pending
            .store(false, Ordering::Relaxed);
    }

    /// whether the callback still has current blocks to take.
    #[must_use]
    pub fn is_ahead(&self) -> bool {
        let incoming = self.control.0.incoming.load(Ordering::Acquire);
        self.lead.currently_active(incoming) > 0
    }

    /// the error that prevents continuing to write with this mark, if there is one.
    fn error_of_generation(&self, mark: MarkGeneration) -> Option<ErrorStreamAudio> {
        match self.control.generation_current() {
            None => Some(ErrorStreamAudio::GenerationExhausted),
            Some(current_item) if current_item != mark => {
                Some(ErrorStreamAudio::GenerationObsolete)
            }
            Some(_) => None,
        }
    }

    /// writes a block starting with the beginning of `restantes`.
    fn write_block(&mut self, mark: MarkGeneration, leftovers_state: &[f32]) -> Step {
        if let Some(error) = self.error_of_generation(mark) {
            return Step::Failure(error);
        }
        if !self.there_is_lead_free() {
            // nobody would take a block out, so the wait would never end
            if self.producer.consumer_closed() {
                return Step::Failure(ErrorStreamAudio::ConsumerDisconnected);
            }
            return Step::WithoutPlace;
        }
        let sequence_length = N.min(leftovers_state.len());
        let mut block_segment = ProcessingBlock {
            mark,
            sequence_length,
            samples: [0.0; N],
        };
        block_segment.samples[..sequence_length]
            .copy_from_slice(&leftovers_state[..sequence_length]);
        let in_zero = leftovers_state[..sequence_length]
            .iter()
            .all(|demonstration| demonstration.to_bits().trailing_zeros() >= 31);
        match self.send_block(block_segment) {
            Ok(()) => {
                self.lead.delivered_message();
                let counter = &self.control.0.blocks_in_zero;
                counter.fetch_add(u64::from(in_zero), Ordering::Relaxed);
                self.control.0.phrase_pending.store(true, Ordering::Relaxed);
                let incoming = self.control.0.incoming.load(Ordering::Relaxed);
                let block_segment = u64::try_from(N).unwrap_or(u64::MAX);
                let depth = self
                    .lead
                    .currently_active(incoming)
                    .saturating_mul(block_segment);
                self.control.0.depth_current.store(depth, Ordering::Relaxed);
                self.control
                    .0
                    .depth_maximum
                    .fetch_max(depth, Ordering::Relaxed);
                Step::Written(sequence_length)
            }
            Err(ErrorSending::Filled(_)) => Step::WithoutPlace,
            Err(ErrorSending::ConsumerClosed(_)) => {
                Step::Failure(ErrorStreamAudio::ConsumerDisconnected)
            }
        }
    }
}

impl<const N: usize> AudioOutput for ProducerAudio<N> {
    type Error = ErrorStreamAudio;

    fn author(&mut self, samples: &[f32]) -> Result<usize, Self::Error> {
        if samples.is_empty() {
            return Ok(0);
        }
        if samples
            .iter()
            .any(|demonstration| !demonstration.is_finite())
        {
            return Err(ErrorStreamAudio::SampleNoFinite);
        }
        let mark = self
            .generation
            .ok_or(ErrorStreamAudio::GenerationNoPrepared)?;
        let mut accepted_items = 0;
        while accepted_items < samples.len() {
            match self.write_block(mark, &samples[accepted_items..]) {
                Step::Written(quantity) => accepted_items += quantity,
                Step::Failure(error) if accepted_items == 0 => return Err(error),
                Step::WithoutPlace | Step::Failure(_) => return Ok(accepted_items),
            }
        }
        Ok(accepted_items)
    }

    fn cut_off(&mut self) -> Result<(), Self::Error> {
        if self.control.0.exhausted.load(Ordering::Acquire) {
            return Err(ErrorStreamAudio::GenerationExhausted);
        }
        // the cut invalidates the phrase in progress: the silence that follows is not an underrun.
        self.control
            .0
            .phrase_pending
            .store(false, Ordering::Relaxed);
        let Some(mark) = self.generation else {
            return Ok(());
        };
        match self.control.0.generation.advance_from(mark) {
            ProgressGeneration::AdvancedStage(_) | ProgressGeneration::MarkObsolete => Ok(()),
            ProgressGeneration::Exhausted => {
                self.control.0.exhausted.store(true, Ordering::Release);
                Err(ErrorStreamAudio::GenerationExhausted)
            }
        }
    }
}
