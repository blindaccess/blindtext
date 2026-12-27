//! the character echo stages. they are numbered after the cut ones so that `diagnostico latencia`
//! summarizes the echo in its own section.

use messages::speak_focus::{
    FIRST_STAGE_ECHO, STAGE_ECHO_FIRST_FRAME, STAGE_ECHO_KEY_ARRIVAL, STAGE_ECHO_ORDER_TO_SPEECH,
    STAGE_ECHO_TEXT_INSERTED,
};

/// an echo stage, in the order it occurs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StageEcho {
    /// the input thread received the key that produces the character.
    KeyArrival,
    /// the inserted text event of the focused object arrived (confirmed mode).
    TextInserted,
    /// the character's order entered the voice engine.
    OrderTOSpeech,
    /// the callback delivered the character's first audible sample.
    FirstFrameAudible,
}

impl StageEcho {
    /// the stage number written on the mark.
    #[must_use]
    pub const fn number(self) -> u8 {
        FIRST_STAGE_ECHO
            + match self {
                Self::KeyArrival => 0,
                Self::TextInserted => 1,
                Self::OrderTOSpeech => 2,
                Self::FirstFrameAudible => 3,
            }
    }

    /// the stage name in the output.
    #[must_use]
    pub const fn object_name(self) -> &'static str {
        match self {
            Self::KeyArrival => STAGE_ECHO_KEY_ARRIVAL,
            Self::TextInserted => STAGE_ECHO_TEXT_INSERTED,
            Self::OrderTOSpeech => STAGE_ECHO_ORDER_TO_SPEECH,
            Self::FirstFrameAudible => STAGE_ECHO_FIRST_FRAME,
        }
    }

    /// the stage that carries that number, if it is an echo one.
    #[must_use]
    pub fn from_number(number: u8) -> Option<Self> {
        [
            Self::KeyArrival,
            Self::TextInserted,
            Self::OrderTOSpeech,
            Self::FirstFrameAudible,
        ]
        .into_iter()
        .find(|stage| stage.number() == number)
    }
}
