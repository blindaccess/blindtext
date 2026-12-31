//! The near silence with which the model starts each phrase.

use super::SAMPLES_PER_FRAME;

/// -50 dBFS, well below the softest consonants of the voice.
const SILENCE: f32 = 0.003;

/// Skips the start of a phrase until its first audible frame.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Opening {
    heard: bool,
    /// Some sample was not a nought, however soft it was.
    has_signal: bool,
}

impl Opening {
    /// Whether the device gave something else than noughts until now.
    pub(super) const fn has_signal(self) -> bool {
        self.has_signal
    }

    // What the listener has to hear. A phrase that is all silence keeps its last frame, but one of
    // only noughts keeps nothing: no voice gives them, so its device has failed.
    pub(super) fn skip<'pcm>(&mut self, pcm: &'pcm [f32], is_last: bool) -> &'pcm [f32] {
        if self.heard {
            return pcm;
        }
        let frames = pcm.chunks(SAMPLES_PER_FRAME);
        self.has_signal |= pcm.iter().any(|sample| *sample != 0.0);
        let kept_frame = if is_last && self.has_signal {
            frames.len().saturating_sub(1)
        } else {
            frames.len()
        };
        let audible = frames
            .into_iter()
            .position(|frame| frame.iter().any(|sample| sample.abs() > SILENCE));
        self.heard = audible.is_some();
        &pcm[(audible.unwrap_or(kept_frame) * SAMPLES_PER_FRAME).min(pcm.len())..]
    }
}

#[cfg(test)]
mod test_suite {
    use super::{Opening, SAMPLES_PER_FRAME};

    fn frames(levels: &[f32]) -> Vec<f32> {
        let frame = |&level| std::iter::repeat_n(level, SAMPLES_PER_FRAME);
        levels.iter().flat_map(frame).collect()
    }

    // Everything counts from the first audible frame, even the silences inside the phrase.
    #[test]
    fn skips_only_the_silence_before_the_voice() {
        let mut opening = Opening::default();
        assert_eq!(opening.skip(&frames(&[0.0, 0.002]), false), [0.0_f32; 0]);
        let pcm = frames(&[0.001, -0.2, 0.0]);
        assert_eq!(opening.skip(&pcm, false), &pcm[SAMPLES_PER_FRAME..]);
        let pause = frames(&[0.0, 0.0]);
        assert_eq!(opening.skip(&pause, false), pause);
    }

    // A phrase without voice still delivers audio, so it does not count as a failure.
    #[test]
    fn a_silent_phrase_keeps_its_last_frame() {
        let pcm = frames(&[0.0, 0.0, 0.001]);
        let kept = Opening::default().skip(&pcm, true).len();
        assert_eq!(kept, SAMPLES_PER_FRAME);
        assert_eq!(Opening::default().skip(&[], true), [0.0_f32; 0]);
        // the signal may be in the part before the last one
        let noughts = frames(&[0.0, 0.0]);
        let mut opening = Opening::default();
        assert_eq!(opening.skip(&frames(&[0.001]), false), [0.0_f32; 0]);
        assert_eq!(opening.skip(&noughts, true).len(), SAMPLES_PER_FRAME);
    }

    // A device that gives only noughts has said nothing, and the phrase is not taken as said.
    #[test]
    fn a_phrase_of_noughts_has_no_audio() {
        let mut opening = Opening::default();
        for is_last in [false, true] {
            assert_eq!(opening.skip(&frames(&[0.0, 0.0]), is_last), [0.0_f32; 0]);
            assert!(!opening.has_signal());
        }
        // one that was heard has it, also after a pause of noughts
        opening.skip(&frames(&[0.2]), false);
        opening.skip(&frames(&[0.0]), true);
        assert!(opening.has_signal());
    }
}
