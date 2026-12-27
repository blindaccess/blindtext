//! Paragraph and line attributes that some applications report next to the character format.

use crate::TextFixed;

/// Line height as the application reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineHeight {
    /// Proportional height in percent of the single line.
    Percent(u16),
    /// Fixed height in tenths of a millimetre.
    TenthsOfMillimetre(u32),
}

/// Vertical alignment of a run against the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerticalAlign {
    Baseline,
    Superscript,
    Subscript,
    Top,
    Middle,
    Bottom,
    /// Raised (positive) or lowered (negative) by a percent of the font height.
    Percent(i16),
}

/// Direction in which lines and characters advance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WritingMode {
    LeftToRightTopToBottom,
    RightToLeftTopToBottom,
    TopToBottomRightToLeft,
    TopToBottomLeftToRight,
}

/// Lines drawn over the text by the `text-decoration` attribute.
// each line is independent, as in CSS: an enum would not combine them.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DecorationLines {
    pub underline: bool,
    pub overline: bool,
    pub line_through: bool,
    pub blink: bool,
}

/// Paragraph attributes reported for the run.
#[derive(Default, PartialEq)]
pub struct ParagraphFormat {
    pub style_name: TextFixed<128>,
    pub line_height: Option<LineHeight>,
    pub writing_mode: Option<WritingMode>,
}
