//! the key cut stages. numbered apart from the focus ones (starting at 101) so that `diagnostico
//! latencia` summarizes the cut in its own section.

use messages::speak_focus::{
    FIRST_STAGE_CUTOFF, STAGE_FIRST_FRAME_AFTER_CUTOFF, STAGE_GENERATION_INCREASE,
    STAGE_KEY_ARRIVAL,
};

/// a cut stage, in the order it occurs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StageCutoff {
    /// the input thread receives the key; the keyboard signal does not carry a source time.
    KeyArrival,
    /// the audio generation rose: the callback will now discard the old.
    GenerationIncrease,
    /// the callback delivers the first frame that no longer belongs to the cut phrase.
    FirstFrameAfterCutoff,
}

impl StageCutoff {
    /// the stage number written on the mark.
    #[must_use]
    pub const fn number(self) -> u8 {
        FIRST_STAGE_CUTOFF
            + match self {
                Self::KeyArrival => 0,
                Self::GenerationIncrease => 1,
                Self::FirstFrameAfterCutoff => 2,
            }
    }

    /// the stage that carries that number, if it is a cut one.
    #[must_use]
    pub fn from_number(number: u8) -> Option<Self> {
        [
            Self::KeyArrival,
            Self::GenerationIncrease,
            Self::FirstFrameAfterCutoff,
        ]
        .into_iter()
        .find(|stage| stage.number() == number)
    }

    /// the stage name in the output.
    #[must_use]
    pub const fn object_name(self) -> &'static str {
        match self {
            Self::KeyArrival => STAGE_KEY_ARRIVAL,
            Self::GenerationIncrease => STAGE_GENERATION_INCREASE,
            Self::FirstFrameAfterCutoff => STAGE_FIRST_FRAME_AFTER_CUTOFF,
        }
    }
}
