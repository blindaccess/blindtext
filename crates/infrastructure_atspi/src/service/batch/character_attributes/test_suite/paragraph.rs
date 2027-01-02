//! What belongs to a whole paragraph and not to its letters.

use super::*;

// Writer reports paragraph style, line height, writing mode, decoration and alignment.
#[test]
fn reads_the_paragraph_and_line_attributes_of_writer() {
    use domain::{DecorationLines, LineHeight, VerticalAlign, WritingMode};

    let bytes = response(
        &[
            ("paragraph-style", "Text Body"),
            ("line-height", "150%"),
            ("writing-mode", "rl-tb"),
            ("text-decoration", "underline line-through"),
            ("vertical-align", "super"),
        ],
        0,
        2,
    );
    let correspondence = MessageText::decode_message(&bytes).unwrap();
    let value_format = read_format(&correspondence, 0, FormatProvider::Atspi)
        .unwrap()
        .value_format;
    assert_eq!(value_format.paragraph.style_name.as_str(), "Text Body");
    assert_eq!(
        value_format.paragraph.line_height,
        Some(LineHeight::Percent(150))
    );
    assert_eq!(
        value_format.paragraph.writing_mode,
        Some(WritingMode::RightToLeftTopToBottom)
    );
    assert_eq!(
        value_format.composition.decoration_lines,
        Some(DecorationLines {
            underline: true,
            line_through: true,
            ..DecorationLines::default()
        })
    );
    assert_eq!(
        value_format.composition.vertical_align,
        Some(VerticalAlign::Superscript)
    );
}

// Fixed heights round to tenths of a millimetre and unknown words are dropped.
#[test]
fn reads_fixed_line_height_and_rejects_unknown_values() {
    use domain::LineHeight;

    let bytes = response(
        &[
            ("line-height", "4.23mm"),
            ("writing-mode", "diagonal"),
            ("text-decoration", "underline wavy"),
            ("vertical-align", "high"),
        ],
        0,
        2,
    );
    let correspondence = MessageText::decode_message(&bytes).unwrap();
    let value_format = read_format(&correspondence, 0, FormatProvider::Atspi)
        .unwrap()
        .value_format;
    assert_eq!(
        value_format.paragraph.line_height,
        Some(LineHeight::TenthsOfMillimetre(42))
    );
    assert!(value_format.paragraph.writing_mode.is_none());
    assert!(value_format.composition.decoration_lines.is_none());
    assert!(value_format.composition.vertical_align.is_none());
}
