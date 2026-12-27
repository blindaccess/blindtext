//! What can be asked of the text of an object, and the call that asks it.

use super::TextGranularity;
use crate::batch::{ArgumentsBatch, INTERFACE_PROPERTIES, METHOD_PROPERTIES_GET};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_TEXT, METHOD_ORG_A11Y_ATSPI_TEXT_GET_STRING_AT_OFFSET,
    METHOD_ORG_A11Y_ATSPI_TEXT_GET_TEXT, PROPERTY_ORG_A11Y_ATSPI_TEXT_CARET_OFFSET,
};

#[derive(Clone, Copy)]
pub(super) enum QueryText {
    Fragment(i32, TextGranularity),
    /// The place of the cursor comes first, and then its fragment.
    AtCaret(TextGranularity),
    CharacterLiteral(i32),
    /// The characters between two places.
    Between(i32, i32),
    Whole,
}

impl QueryText {
    // Where the text of the answer starts, if it was asked by its places.
    pub(super) const fn start(self) -> i32 {
        match self {
            Self::Between(start, _) => start,
            _ => 0,
        }
    }

    pub(super) fn call(self) -> (&'static str, &'static str, ArgumentsBatch<'static>) {
        const TEXT: &str = INTERFACE_ORG_A11Y_ATSPI_TEXT;
        match self {
            Self::AtCaret(_) => (
                INTERFACE_PROPERTIES,
                METHOD_PROPERTIES_GET,
                ArgumentsBatch::TwoTexts(TEXT, PROPERTY_ORG_A11Y_ATSPI_TEXT_CARET_OFFSET),
            ),
            Self::Fragment(offset, granularity) => (
                TEXT,
                METHOD_ORG_A11Y_ATSPI_TEXT_GET_STRING_AT_OFFSET,
                ArgumentsBatch::TwoIntegers(offset, granularity.input_value()),
            ),
            Self::CharacterLiteral(offset) => (
                TEXT,
                METHOD_ORG_A11Y_ATSPI_TEXT_GET_TEXT,
                ArgumentsBatch::RangeText(offset, offset.saturating_add(1)),
            ),
            Self::Between(start, end) => (
                TEXT,
                METHOD_ORG_A11Y_ATSPI_TEXT_GET_TEXT,
                ArgumentsBatch::RangeText(start, end),
            ),
            Self::Whole => (
                TEXT,
                METHOD_ORG_A11Y_ATSPI_TEXT_GET_TEXT,
                ArgumentsBatch::RangeText(0, -1),
            ),
        }
    }
}
