//! What is asked about a text.

use domain::{CharacterFormat, RangeText};

/// How a piece of text looks.
pub struct SegmentFormat {
    pub value_format: CharacterFormat,
    pub range_extent: RangeText,
}
