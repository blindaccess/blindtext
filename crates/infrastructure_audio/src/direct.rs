//! Caller-driven ALSA output for a stereo speech processor.

use std::ffi::CStr;
use std::num::NonZeroU32;

use ffi_alsa::{Pcm, PcmError};
use ffi_pipewire::ProcessAudio;
use thiserror::Error;

const BLOCK: usize = 64;
const WOULD_BLOCK: std::ffi::c_long = -11;
const UNDERRUN: std::ffi::c_long = -32;

/// Failures opening or feeding direct playback.
#[derive(Debug, Error)]
pub enum DirectOutputError {
    #[error("Expected a stereo processor with a nonempty buffer")]
    InvalidProcessor,
    #[error("The audio device takes no more sound")]
    Stalled,
    #[error(transparent)]
    Device(#[from] PcmError),
}

/// Keep one block until ALSA accepts every frame.
pub struct DirectOutput<P> {
    pcm: Pcm,
    processor: P,
    pending: PendingFrames,
}

impl<P: ProcessAudio> DirectOutput<P> {
    /// Open the selected PCM at the engine rate on the playback thread.
    ///
    /// # Errors
    /// Rejects incompatible processors and propagates device setup failures.
    pub fn open(
        device: &CStr,
        frequency: NonZeroU32,
        processor: P,
    ) -> Result<Self, DirectOutputError> {
        let size = processor.maximum_frames().min(BLOCK);
        if processor.channels() != 2 || size == 0 {
            return Err(DirectOutputError::InvalidProcessor);
        }
        Ok(Self {
            pcm: Pcm::open(device, frequency)?,
            processor,
            pending: PendingFrames::new(size),
        })
    }

    /// Try one transfer. Wait for the device before retrying a zero result.
    ///
    /// # Errors
    /// Propagates permanent transfer failures and failed underrun recovery.
    pub fn process(&mut self) -> Result<usize, DirectOutputError> {
        let frames = self.pending.remaining(&mut self.processor);
        match self.pcm.write(frames) {
            Ok(count) => {
                self.pending.offset += count;
                Ok(count)
            }
            Err(PcmError::Transfer(WOULD_BLOCK)) => Ok(0),
            Err(PcmError::Transfer(UNDERRUN)) => {
                self.pcm.prepare()?;
                Ok(0)
            }
            Err(error) => Err(error.into()),
        }
    }
}

// Retain only the unwritten suffix between calls.
struct PendingFrames {
    frames: [[i16; 2]; BLOCK],
    offset: usize,
    size: usize,
}

impl PendingFrames {
    // Start empty so the first transfer requests fresh audio.
    fn new(size: usize) -> Self {
        Self {
            frames: [[0; 2]; BLOCK],
            offset: size,
            size,
        }
    }

    // Never consume another processor block during a short write, unless the voice was cut.
    fn remaining(&mut self, processor: &mut impl ProcessAudio) -> &[[i16; 2]] {
        if self.offset == self.size || processor.is_cut() {
            let mut samples = [0.0; BLOCK * 2];
            processor.execute_processing(&mut samples[..self.size * 2]);
            for (frame, pair) in self.frames[..self.size]
                .iter_mut()
                .zip(samples.as_chunks::<2>().0)
            {
                *frame = [signed_sample(pair[0]), signed_sample(pair[1])];
            }
            self.offset = 0;
        }
        &self.frames[self.offset..self.size]
    }
}

// Saturating float conversion maps NaN to silence and clips both endpoints.
#[allow(clippy::cast_possible_truncation)]
fn signed_sample(sample: f32) -> i16 {
    (sample * 32_768.0).round() as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    // Provide distinguishable channels and a smaller capacity than the output block. It counts its
    // blocks, and says whether the last one is of a voice that was cut and whether the next one
    // will be cut while it is given.
    struct Stereo(u32, bool, bool);

    impl ProcessAudio for Stereo {
        fn channels(&self) -> u8 {
            2
        }
        fn maximum_frames(&self) -> usize {
            3
        }
        fn is_cut(&self) -> bool {
            self.1
        }
        fn execute_processing(&mut self, output: &mut [f32]) {
            self.0 += 1;
            self.1 = std::mem::take(&mut self.2);
            output.copy_from_slice(&[-1.0, 1.0, 0.5, -0.5, f32::NAN, 2.0]);
        }
    }

    // A blocked write and a partial write must not skip speech.
    #[test]
    fn keeps_unwritten_stereo_frames() {
        let mut processor = Stereo(0, false, false);
        let mut pending = PendingFrames::new(3);
        let expected = [[i16::MIN, i16::MAX], [16384, -16384], [0, i16::MAX]];
        assert_eq!(pending.remaining(&mut processor), expected);
        assert_eq!(pending.remaining(&mut processor), expected);
        pending.offset += 1;
        assert_eq!(pending.remaining(&mut processor), &expected[1..]);
        assert_eq!(processor.0, 1);
        pending.offset += 2;
        assert_eq!(pending.remaining(&mut processor), expected);
        assert_eq!(processor.0, 2);
        // a cut leaves out what is left of the old block
        pending.offset += 1;
        processor.1 = true;
        assert_eq!(pending.remaining(&mut processor), expected);
        assert_eq!(processor.0, 3);
        // also one that was cut while it was given, whatever the device took of it
        for taken in [0, 1] {
            (processor.0, processor.2) = (0, true);
            pending.offset = 3;
            assert_eq!(pending.remaining(&mut processor), expected);
            pending.offset += taken;
            for _ in 0..2 {
                assert_eq!(pending.remaining(&mut processor), expected);
                assert_eq!(processor.0, 2);
            }
        }
    }

    // Drive the ALSA plugin at the native voice rate.
    #[test]
    fn writes_at_voice_rate() -> Result<(), DirectOutputError> {
        let rate = NonZeroU32::new(22_050).ok_or(DirectOutputError::InvalidProcessor)?;
        let mut output = DirectOutput::open(c"null", rate, Stereo(0, false, false))?;
        for _ in 0..256 {
            assert_eq!(output.process()?, 3);
        }
        assert_eq!(output.processor.0, 256);
        Ok(())
    }
}
