//! Sequential delivery of PCM with per-chunk measurement and order validity.

use std::time::{Duration, Instant};

use concurrency::{CounterGeneration, MarkGeneration};
use ffi_onnxruntime::CancellationOnnx;

use super::opening::Opening;
use super::{DecoderPiper, PacePiper};
use super::{ErrorDecoderPiper, ErrorRatePiper, OrderDecodingPiper, RatePiper, SegmentPiper};
use crate::piper::LatentPiper;

/// Generation that received the order that produced the latent.
#[derive(Clone, Copy)]
pub struct ValidityPiper<'counter> {
    counter: &'counter CounterGeneration,
    mark: MarkGeneration,
}

impl<'counter> ValidityPiper<'counter> {
    /// Binds the order's original mark to the counter that emitted it.
    #[must_use]
    pub const fn of_order(counter: &'counter CounterGeneration, mark: MarkGeneration) -> Self {
        Self { counter, mark }
    }

    fn is_current_item(self) -> bool {
        self.counter.is_current_item(self.mark)
    }
}

/// The receiver's decision when trying to publish a block with its mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcceptancePcmPiper {
    Queued { audio_pending: Duration },
    Denied,
}

/// What happened when trying to emit the next chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateStreamPiper {
    Emitted(SegmentPiper),
    Denied,
    Obsolete,
    Completed,
}

/// Failure to decode or confirm the delivered chunk.
#[derive(Debug, thiserror::Error)]
pub enum ErrorStreamPiper {
    #[error(transparent)]
    Decoder(#[from] ErrorDecoderPiper),
    #[error(transparent)]
    Rate(#[from] ErrorRatePiper),
}

/// Cursor of a split phrase. Keeps the generation captured before encoding.
pub struct StreamSegmentsPiper<'order> {
    latent: &'order LatentPiper<'order>,
    pace: RatePiper,
    order: OrderDecodingPiper<'order>,
    validity: ValidityPiper<'order>,
    opening: Opening,
}

impl<'order> StreamSegmentsPiper<'order> {
    /// Prepares the cursor and the inference options of a Daniela order.
    ///
    /// `audio_pending` is what is left to play of the previous phrases. A decoder with fixed
    /// windows fills them and does not use the pace.
    ///
    /// # Errors
    ///
    /// Propagates the error from preparing ONNX Runtime options.
    pub fn new<'model>(
        message_decoder: &'order DecoderPiper<'model>,
        latent: &'order LatentPiper<'order>,
        pace: PacePiper,
        audio_pending: Duration,
        validity: ValidityPiper<'order>,
    ) -> Result<(Self, CancellationOnnx<'model>), ErrorStreamPiper> {
        let (order, cancel) = message_decoder.prepare_order()?;
        let (frames, margin) = (latent.form().pictures, message_decoder.margin);
        let audio_stream = Self {
            latent,
            pace: RatePiper::new(pace, frames, margin, audio_pending)
                .with_windows(message_decoder.windows()),
            order,
            validity,
            opening: Opening::default(),
        };
        Ok((audio_stream, cancel))
    }

    /// The pace that this phrase leaves for the next one.
    #[must_use]
    pub const fn pace(&self) -> PacePiper {
        self.pace.pace()
    }

    /// Whether the device gave something else than noughts for this piece.
    #[must_use]
    pub const fn has_signal(&self) -> bool {
        self.opening.has_signal()
    }

    /// Decodes a chunk if the mark is still valid and adjusts the pace when publishing it.
    ///
    /// Checks the mark before inferring and just before invoking the receiver. The receiver gets
    /// the same mark to apply its queue validity control when publishing. Measures from the chunk's
    /// preparation to the PCM, before calling the receiver. The receiver does not get the silence
    /// before the voice. If the receiver rejects the block, it keeps the pending chunk for a retry.
    ///
    /// # Errors
    ///
    /// Propagates chunk decoding and confirmation failures.
    pub fn emit_next(
        &mut self,
        space: &mut [f32],
        receive: impl FnOnce(&[f32], MarkGeneration) -> AcceptancePcmPiper,
    ) -> Result<StateStreamPiper, ErrorStreamPiper> {
        if !self.validity.is_current_item() {
            return Ok(StateStreamPiper::Obsolete);
        }
        let Some(range_segment) = self.pace.following() else {
            return Ok(StateStreamPiper::Completed);
        };
        let is_last = self.pace.is_last(range_segment);
        let startup_state = Instant::now();
        self.order
            .decode_segment(self.latent, range_segment, space, |pcm| {
                if !self.validity.is_current_item() {
                    return Ok(StateStreamPiper::Obsolete);
                }
                let inference = startup_state.elapsed();
                let mut opening = self.opening;
                let audible = opening.skip(pcm, is_last);
                let mut pending = Duration::ZERO;
                if !audible.is_empty() {
                    let AcceptancePcmPiper::Queued { audio_pending } =
                        receive(audible, self.validity.mark)
                    else {
                        return Ok(StateStreamPiper::Denied);
                    };
                    pending = audio_pending;
                }
                self.opening = opening;
                self.pace.confirm(range_segment, inference, pending)?;
                Ok(StateStreamPiper::Emitted(range_segment))
            })?
    }
}
