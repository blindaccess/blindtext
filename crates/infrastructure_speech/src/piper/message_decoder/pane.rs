use std::num::NonZeroUsize;
use std::ops::Range;

use super::{CHANNELS, ErrorDecoderPiper, SAMPLES_PER_FRAME, SegmentPiper};
use crate::piper::FormLatentPiper;

#[cfg(test)]
mod test_suite;

#[derive(Debug)]
pub(super) struct WindowPiper {
    context: Range<usize>,
    /// Frames after a phrase that is shorter than a fixed window.
    padding: usize,
    center_pcm: Range<usize>,
    samples: i64,
}

impl WindowPiper {
    pub(super) fn capacity_area(
        greatest: NonZeroUsize,
        margin: usize,
    ) -> Result<usize, ErrorDecoderPiper> {
        greatest
            .get()
            .saturating_add(margin.saturating_mul(2))
            .checked_mul(CHANNELS)
            .filter(|&quantity| quantity <= (isize::MAX as usize) / size_of::<f32>())
            .ok_or(ErrorDecoderPiper::DimensionOutsideOfRange)
    }

    pub(super) fn calculate(
        range_segment: SegmentPiper,
        total: usize,
        margin: usize,
    ) -> Result<Self, ErrorDecoderPiper> {
        if range_segment.startup_state >= total {
            return Err(ErrorDecoderPiper::StartOutsideOfLatent);
        }
        let final_segment = range_segment
            .startup_state
            .saturating_add(range_segment.pictures.get())
            .min(total);
        let start_context = range_segment.startup_state.saturating_sub(margin);
        let final_context = final_segment.saturating_add(margin).min(total);
        let samples = (final_context - start_context)
            .checked_mul(SAMPLES_PER_FRAME)
            .and_then(|quantity| i64::try_from(quantity).ok())
            .ok_or(ErrorDecoderPiper::DimensionOutsideOfRange)?;
        let start_pcm = (range_segment.startup_state - start_context) * SAMPLES_PER_FRAME;
        let final_pcm = (final_segment - start_context) * SAMPLES_PER_FRAME;
        Ok(Self {
            context: start_context..final_context,
            padding: 0,
            center_pcm: start_pcm..final_pcm,
            samples,
        })
    }

    /// Fills a fixed width with earlier frames or, in a shorter phrase, after its end.
    pub(super) fn widen(self, width: usize, total: usize) -> Result<Self, ErrorDecoderPiper> {
        if self.width() > width {
            return Err(ErrorDecoderPiper::DimensionOutsideOfRange);
        }
        let start = self.context.start.min(total.saturating_sub(width));
        let context = start..total.min(start + width);
        let shift = (self.context.start - start) * SAMPLES_PER_FRAME;
        let samples = width
            .checked_mul(SAMPLES_PER_FRAME)
            .and_then(|quantity| i64::try_from(quantity).ok())
            .ok_or(ErrorDecoderPiper::DimensionOutsideOfRange)?;
        Ok(Self {
            padding: width - context.len(),
            context,
            center_pcm: self.center_pcm.start + shift..self.center_pcm.end + shift,
            samples,
        })
    }

    pub(super) fn copy_latent<'space>(
        &self,
        latent: &[f32],
        form: FormLatentPiper,
        space: &'space mut [f32],
    ) -> Result<&'space mut [f32], ErrorDecoderPiper> {
        if form.channels != CHANNELS
            || form.pictures.checked_mul(CHANNELS) != Some(latent.len())
            || self.context.end > form.pictures
        {
            return Err(ErrorDecoderPiper::LatentIncompatible);
        }
        // The window was computed with form.pictures. The chunk is non-empty and within the
        // channel.
        let width = self.width();
        let necessary_items = width * CHANNELS;
        let destination = space
            .get_mut(..necessary_items)
            .ok_or(ErrorDecoderPiper::AreaInsufficient { necessary_items })?;
        for (origin_state, audio_channel) in latent
            .chunks_exact(form.pictures)
            .zip(destination.chunks_exact_mut(width))
        {
            let (frames, padding) = audio_channel.split_at_mut(self.context.len());
            frames.copy_from_slice(&origin_state[self.context.clone()]);
            // The last frame is silence, so repeating it does not change the end of the voice.
            padding.fill(origin_state[self.context.end - 1]);
        }
        Ok(destination)
    }

    pub(super) const fn width(&self) -> usize {
        self.context.end - self.context.start + self.padding
    }

    pub(super) const fn samples(&self) -> i64 {
        self.samples
    }

    pub(super) fn center_pcm(&self) -> Range<usize> {
        self.center_pcm.clone()
    }
}
