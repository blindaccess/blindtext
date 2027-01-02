use std::fmt::Write as _;

use domain::{
    CharacterFormat, DecorationLines, LineHeight, StrikeThrough, VerticalAlign, WritingMode,
};

use super::composition::save_spacing;

// Decode the paragraph and line attributes exposed by LibreOffice and the ATK bridge.
pub(super) fn save_extended(value_format: &mut CharacterFormat, keycode: &str, value: &str) {
    match keycode {
        "paragraph-style" => save_style_name(value_format, value),
        "line-height" => value_format.paragraph.line_height = read_line_height(value),
        "writing-mode" => value_format.paragraph.writing_mode = read_writing_mode(value),
        "text-decoration" => {
            value_format.composition.decoration_lines = read_decoration_lines(value);
        }
        "vertical-align" => {
            value_format.composition.vertical_align = read_vertical_align(value);
        }
        _ => save_spacing(&mut value_format.dimensions, keycode, value),
    }
}

// Keep the style name only when it fits whole.
fn save_style_name(value_format: &mut CharacterFormat, value: &str) {
    let style_name = &mut value_format.paragraph.style_name;
    style_name.clear();
    if style_name.write_str(value.trim()).is_err() || style_name.trimmed() {
        style_name.clear();
    }
}

// Read a proportional height in percent or a fixed one in millimetres.
fn read_line_height(value: &str) -> Option<LineHeight> {
    if let Some(percent) = value.strip_suffix('%') {
        return percent.trim().parse().ok().map(LineHeight::Percent);
    }
    let millimetres: f64 = value.strip_suffix("mm")?.trim().parse().ok()?;
    if !(0.0..=10_000.0).contains(&millimetres) {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let tenths = (millimetres * 10.0).round() as u32;
    Some(LineHeight::TenthsOfMillimetre(tenths))
}

// Decode the CSS writing modes that LibreOffice reports.
fn read_writing_mode(value: &str) -> Option<WritingMode> {
    match value {
        "lr-tb" | "lr" => Some(WritingMode::LeftToRightTopToBottom),
        "rl-tb" | "rl" => Some(WritingMode::RightToLeftTopToBottom),
        "tb-rl" | "tb" => Some(WritingMode::TopToBottomRightToLeft),
        "tb-lr" => Some(WritingMode::TopToBottomLeftToRight),
        _ => None,
    }
}

// Leave out what two attributes say in opposite ways, because nobody knows which one is right.
pub(super) fn drop_contradictions(value_format: &mut CharacterFormat) {
    let Some(lines) = value_format.composition.decoration_lines else {
        return;
    };
    let decoration = &mut value_format.decoration;
    let has_none = lines == DecorationLines::default();
    let is_struck = decoration.strike == StrikeThrough::Yes;
    if has_none && (is_struck || decoration.underline.is_some()) {
        if is_struck {
            decoration.strike = StrikeThrough::Unknown;
        }
        decoration.underline = None;
        value_format.composition.decoration_lines = None;
    }
}

// Read every line the decoration lists; an unknown word discards the value, and no word says nothing.
fn read_decoration_lines(value: &str) -> Option<DecorationLines> {
    if value.trim().is_empty() {
        return None;
    }
    let mut lines = DecorationLines::default();
    for word in value.split_whitespace() {
        match word {
            "none" => {}
            "underline" => lines.underline = true,
            "overline" => lines.overline = true,
            "line-through" => lines.line_through = true,
            "blink" => lines.blink = true,
            _ => return None,
        }
    }
    Some(lines)
}

// Decode the vertical alignment keywords.
fn read_vertical_align(value: &str) -> Option<VerticalAlign> {
    match value {
        "baseline" => Some(VerticalAlign::Baseline),
        "super" => Some(VerticalAlign::Superscript),
        "sub" => Some(VerticalAlign::Subscript),
        "top" | "text-top" => Some(VerticalAlign::Top),
        "middle" => Some(VerticalAlign::Middle),
        "bottom" | "text-bottom" => Some(VerticalAlign::Bottom),
        _ => value
            .strip_suffix('%')?
            .trim()
            .parse()
            .ok()
            .map(VerticalAlign::Percent),
    }
}
