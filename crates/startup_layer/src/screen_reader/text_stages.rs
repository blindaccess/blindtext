//! The cursor text stages (f11.012). They are numbered after the voice worker's so that
//! `diagnostico latencia` summarizes the text in its own section.

use messages::speak_focus::{
    FIRST_STAGE_TEXT, STAGE_TEXT_CURSOR, STAGE_TEXT_FIRST_FRAME, STAGE_TEXT_KEY,
    STAGE_TEXT_ORDER_TO_SPEECH, STAGE_TEXT_TEXT,
};

/// A cursor text stage, in the order in which it occurs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StageText {
    /// The input thread saw the navigation key that moved the cursor.
    KeyNavigation,
    /// The `object:text-caret-moved` event of the focused object arrived.
    CursorReceived,
    /// The `GetStringAtOffset` reply arrived.
    TextReceived,
    /// The order with the text entered the voice engine.
    OrderTOSpeech,
    /// The callback delivered the text's first audible sample.
    FirstFrameAudible,
}

impl StageText {
    /// the stage number written on the mark.
    #[must_use]
    pub const fn number(self) -> u8 {
        FIRST_STAGE_TEXT
            + match self {
                Self::KeyNavigation => 0,
                Self::CursorReceived => 1,
                Self::TextReceived => 2,
                Self::OrderTOSpeech => 3,
                Self::FirstFrameAudible => 4,
            }
    }

    /// the stage name in the output.
    #[must_use]
    pub const fn object_name(self) -> &'static str {
        match self {
            Self::KeyNavigation => STAGE_TEXT_KEY,
            Self::CursorReceived => STAGE_TEXT_CURSOR,
            Self::TextReceived => STAGE_TEXT_TEXT,
            Self::OrderTOSpeech => STAGE_TEXT_ORDER_TO_SPEECH,
            Self::FirstFrameAudible => STAGE_TEXT_FIRST_FRAME,
        }
    }

    /// The stage carrying that number, if it is a text stage.
    #[must_use]
    pub fn from_number(number: u8) -> Option<Self> {
        [
            Self::KeyNavigation,
            Self::CursorReceived,
            Self::TextReceived,
            Self::OrderTOSpeech,
            Self::FirstFrameAudible,
        ]
        .into_iter()
        .find(|stage| stage.number() == number)
    }
}
