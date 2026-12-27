//! Size of each segment: the voice starts soon and does not run out of audio.

#[cfg(test)]
mod test_suite;

use std::num::NonZeroUsize;
use std::time::Duration;

use domain::DanielaDuration;

use super::{SAMPLES_PER_FRAME, SegmentPiper, WindowsPiper};

/// Frames of silence at the start of a phrase, which are not played.
const OPENING: usize = 5;
/// Frames that every segment adds at least, in case the system delays the next one.
const RESERVE: usize = 8;
/// One sixth is added to the measured time for the same reason.
const SAFETY: u32 = 6;

/// Piper pace configuration or confirmation failures.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ErrorRatePiper {
    #[error("piper.limites_tramos_invalidos")]
    LimitsInvalid,
    #[error("piper.tramo_no_pendiente")]
    SegmentNoPending,
}

/// Time that a device takes for each frame of a window, in its last three windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CostPiper([Duration; 3]);

impl CostPiper {
    /// Starts from a single window.
    #[must_use]
    pub fn new_item(inference: Duration, width: usize) -> Self {
        Self([per_frame(inference, width); 3])
    }

    fn add(&mut self, inference: Duration, width: usize) {
        self.0.rotate_left(1);
        self.0[2] = per_frame(inference, width);
    }

    // The middle one, so a single slow window does not change the next phrase.
    fn typical(self) -> Duration {
        let mut sorted = self.0;
        sorted.sort_unstable();
        sorted[1]
    }
}

/// What the segments of every phrase depend on: the device and the speed of the voice.
#[derive(Clone, Copy, Debug)]
pub struct PacePiper {
    cost: CostPiper,
    playback: Duration,
    /// Frames whose audio waits for the next ones, because the voice changes its speed.
    held: usize,
    ceiling: NonZeroUsize,
}

impl PacePiper {
    /// Takes the duration that the audio has after the model, and the longest segment.
    #[must_use]
    pub fn new_item(
        frequency_hz: u32,
        duration: DanielaDuration,
        ceiling: NonZeroUsize,
        cost: CostPiper,
    ) -> Self {
        let nanos = SAMPLES_PER_FRAME as u64 * 10_000_000 * u64::from(duration.percentage());
        Self {
            cost,
            playback: Duration::from_nanos(nanos / u64::from(frequency_hz.max(1))),
            held: 0,
            ceiling,
        }
    }

    /// Counts the audio that the change of speed keeps until more arrives.
    #[must_use]
    pub fn with_held(mut self, audio: Duration) -> Self {
        let frames = audio.as_nanos().div_ceil(self.playback.as_nanos().max(1));
        self.held = usize::try_from(frames).unwrap_or(usize::MAX);
        self
    }
}

/// Cursor of a phrase. The caller measures each segment and delivers its audio.
#[derive(Debug)]
pub struct RatePiper {
    pace: PacePiper,
    total_frames: usize,
    startup_state: usize,
    margin: usize,
    pending: Duration,
    windows: Option<WindowsPiper>,
}

impl RatePiper {
    /// Starts a phrase while some audio of the previous ones may still be pending.
    #[must_use]
    pub const fn new_item(
        pace: PacePiper,
        total_frames: usize,
        margin: usize,
        pending: Duration,
    ) -> Self {
        Self {
            pace,
            total_frames,
            startup_state: 0,
            margin,
            pending,
            windows: None,
        }
    }

    /// Fills the fixed windows of the device, if it has them, instead of adapting the size.
    #[must_use]
    pub const fn with_windows(mut self, windows: Option<WindowsPiper>) -> Self {
        self.windows = windows;
        self
    }

    /// The pace with the time of the segments of this phrase, for the next one.
    #[must_use]
    pub const fn pace(&self) -> PacePiper {
        self.pace
    }

    /// Whether the phrase ends with this segment.
    #[must_use]
    pub const fn is_last(&self, range_segment: SegmentPiper) -> bool {
        range_segment.startup_state + range_segment.pictures.get() >= self.total_frames
    }

    /// Proposes the next chunk, trimmed at the end of the latent.
    ///
    /// The same chunk may be requested again while its delivery is unconfirmed.
    #[must_use]
    pub fn following(&self) -> Option<SegmentPiper> {
        if let Some(windows) = self.windows {
            return windows.segment(self.startup_state, self.total_frames);
        }
        let missing = NonZeroUsize::new(self.total_frames - self.startup_state)?;
        let extent = self.extent();
        // The end has no margin after it, so the last segment takes that room.
        let is_end = missing.get() <= extent.get().saturating_add(self.margin);
        Some(SegmentPiper {
            startup_state: self.startup_state,
            pictures: if is_end { missing } else { extent },
        })
    }

    /// Confirms the delivery of a segment and moves to the next one.
    ///
    /// `inference` goes from the preparation of the window to its audio. `audio_pending` is what
    /// is left to play just after the delivery. A failure or a cut is not confirmed.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorRatePiper::SegmentNoPending`] if the chunk differs from the current proposal.
    pub fn confirm(
        &mut self,
        range_segment: SegmentPiper,
        inference: Duration,
        audio_pending: Duration,
    ) -> Result<(), ErrorRatePiper> {
        if self.following() != Some(range_segment) {
            return Err(ErrorRatePiper::SegmentNoPending);
        }
        let width = self.width(range_segment);
        self.pace.cost.add(inference, width);
        self.startup_state += range_segment.pictures.get();
        self.pending = audio_pending;
        Ok(())
    }

    // The largest segment that arrives on time, or the smallest one that does not lose ground.
    fn extent(&self) -> NonZeroUsize {
        let typical = self.pace.cost.typical();
        let cost = typical.saturating_add(typical / SAFETY);
        let margins = self.margin.saturating_mul(2);
        let repeated = cost.saturating_mul(u32::try_from(margins).unwrap_or(u32::MAX));
        let gained = self.pace.playback.saturating_sub(cost);
        let steady = times(repeated, gained).max(RESERVE);
        let opening = if self.startup_state == 0 {
            OPENING.saturating_add(self.pace.held)
        } else {
            0
        };
        let on_time = times(self.pending, cost).saturating_sub(margins);
        let extent = steady.saturating_add(opening).max(on_time);
        NonZeroUsize::new(extent).map_or(self.pace.ceiling, |extent| extent.min(self.pace.ceiling))
    }

    // Frames that the decoder receives for a segment, with its margins.
    fn width(&self, range_segment: SegmentPiper) -> usize {
        let end = range_segment.startup_state + range_segment.pictures.get();
        let before = range_segment.startup_state.min(self.margin);
        before + range_segment.pictures.get() + (self.total_frames - end).min(self.margin)
    }
}

fn per_frame(inference: Duration, width: usize) -> Duration {
    inference / u32::try_from(width.max(1)).unwrap_or(u32::MAX)
}

// How many times a duration contains another one.
fn times(total: Duration, part: Duration) -> usize {
    usize::try_from(total.as_nanos() / part.as_nanos().max(1)).unwrap_or(usize::MAX)
}
