//! The voice worker's stages. They are numbered separately (starting at 131) and carry the cause of
//! the phrase that originated them (that of the focus, the key or the text; the loop notes it with
//! `assign_cause` when sending each order), not the engine's order number: they serve to attribute the
//! gap between the first part and the continuation
//! (`docs/mediciones/2026-11-18-hueco-continuacion.md`).

use messages::speak_focus::{
    FIRST_STAGE_SPEECH, STAGE_SPEECH_END, STAGE_SPEECH_FIRST_PCM, STAGE_SPEECH_ORDER_TAKEN,
};

/// A worker stage for an order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StageSpeech {
    /// The worker took the order from its queue.
    Taken,
    /// The worker produced the order's first signal sample.
    FirstPcm,
    /// The order's synthesis ended.
    End,
}

impl StageSpeech {
    /// the stage number written on the mark.
    #[must_use]
    pub const fn number(self) -> u8 {
        FIRST_STAGE_SPEECH
            + match self {
                Self::Taken => 0,
                Self::FirstPcm => 1,
                Self::End => 2,
            }
    }

    /// The stage carrying that number, if it is a worker stage.
    #[must_use]
    pub fn from_number(number: u8) -> Option<Self> {
        [Self::Taken, Self::FirstPcm, Self::End]
            .into_iter()
            .find(|stage| stage.number() == number)
    }

    /// the stage name in the output.
    #[must_use]
    pub const fn object_name(self) -> &'static str {
        match self {
            Self::Taken => STAGE_SPEECH_ORDER_TAKEN,
            Self::FirstPcm => STAGE_SPEECH_FIRST_PCM,
            Self::End => STAGE_SPEECH_END,
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::StageSpeech;

    #[test]
    fn numbers_follow_continuation_numbers_and_are_recovered() {
        assert_eq!(StageSpeech::Taken.number(), 131);
        assert_eq!(StageSpeech::FirstPcm.number(), 132);
        assert_eq!(StageSpeech::End.number(), 133);
        for stage in [StageSpeech::Taken, StageSpeech::FirstPcm, StageSpeech::End] {
            assert_eq!(StageSpeech::from_number(stage.number()), Some(stage));
        }
        assert_eq!(StageSpeech::from_number(130), None);
        assert_eq!(StageSpeech::from_number(134), None);
    }
}
