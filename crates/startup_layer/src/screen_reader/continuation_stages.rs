//! the stages of a focus continuation. numbered apart from the focus ones (starting at 121) so that
//! `diagnostico latencia` and the gap measurement find them by number.
//!
//! the continuation is the second order of a presentation: it is queued when the focus batch ends,
//! and its first pcm enters the audio ring after the first part. the difference between those two
//! marks and the end of the first part is the gap measured in
//! `docs/mediciones/2026-11-18-hueco-continuacion.md`.

use messages::speak_focus::{
    FIRST_STAGE_CONTINUATION, STAGE_CONTINUATION_FIRST_PCM, STAGE_CONTINUATION_QUEUED,
};

/// a stage of the continuation, in the order it occurs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StageContinuation {
    /// the second part entered the voice engine's queue.
    Enqueued,
    /// the audio ring accepted the first samples of the second part.
    FirstPcm,
}

impl StageContinuation {
    /// the stage number written on the mark.
    #[must_use]
    pub const fn number(self) -> u8 {
        FIRST_STAGE_CONTINUATION
            + match self {
                Self::Enqueued => 0,
                Self::FirstPcm => 1,
            }
    }

    /// the stage that carries that number, if it belongs to the continuation.
    #[must_use]
    pub fn from_number(number: u8) -> Option<Self> {
        [Self::Enqueued, Self::FirstPcm]
            .into_iter()
            .find(|stage| stage.number() == number)
    }

    /// the stage name in the output.
    #[must_use]
    pub const fn object_name(self) -> &'static str {
        match self {
            Self::Enqueued => STAGE_CONTINUATION_QUEUED,
            Self::FirstPcm => STAGE_CONTINUATION_FIRST_PCM,
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::StageContinuation;

    #[test]
    fn numbers_follow_echo_numbers_and_are_recovered() {
        assert_eq!(StageContinuation::Enqueued.number(), 121);
        assert_eq!(StageContinuation::FirstPcm.number(), 122);
        for stage in [StageContinuation::Enqueued, StageContinuation::FirstPcm] {
            assert_eq!(StageContinuation::from_number(stage.number()), Some(stage));
        }
        assert_eq!(StageContinuation::from_number(120), None);
        assert_eq!(StageContinuation::from_number(123), None);
    }
}
