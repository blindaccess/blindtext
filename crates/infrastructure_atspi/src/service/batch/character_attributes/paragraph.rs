use std::fmt::Write as _;

use domain::{CharacterFormat, DecorationLines, LineHeight, VerticalAlign, WritingMode};

use super::composition::save_spacing;

// Decode the paragraph and line attributes exposed by LibreOffice and the ATK bridge.
pub(super) fn save_extended(value_format: &mut CharacterFormat, keycode: &str, input_value: &str) {
    match keycode {
        "paragraph-style" => save_style_name(value_format, input_value),
        "line-height" => value_format.paragraph.line_height = read_line_height(input_value),
        "writing-mode" => value_format.paragraph.writing_mode = read_writing_mode(input_value),
        "text-decoration" => {
            value_format.composition.decoration_lines = read_decoration_lines(input_value);
        }
        "vertical-align" => {
            value_format.composition.vertical_align = read_vertical_align(input_value);
        }
        _ => save_spacing(&mut value_format.dimensions, keycode, input_value),
    }
}

// Keep the style name only when it fits whole.
fn save_style_name(value_format: &mut CharacterFormat, input_value: &str) {
    let style_name = &mut value_format.paragraph.style_name;
    style_name.clear();
    if style_name.write_str(input_value.trim()).is_err() || style_name.trimmed() {
        style_name.clear();
    }
}

// Read a proportional height in percent or a fixed one in millimetres.
fn read_line_height(input_value: &str) -> Option<LineHeight> {
    if let Some(percent) = input_value.strip_suffix('%') {
        return percent.trim().parse().ok().map(LineHeight::Percent);
    }
    let millimetres: f64 = input_value.strip_suffix("mm")?.trim().parse().ok()?;
    if !(0.0..=10_000.0).contains(&millimetres) {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let tenths = (millimetres * 10.0).round() as u32;
    Some(LineHeight::TenthsOfMillimetre(tenths))
}

// Decode the CSS writing modes that LibreOffice reports.
fn read_writing_mode(input_value: &str) -> Option<WritingMode> {
    match input_value {
        "lr-tb" | "lr" => Some(WritingMode::LeftToRightTopToBottom),
        "rl-tb" | "rl" => Some(WritingMode::RightToLeftTopToBottom),
        "tb-rl" | "tb" => Some(WritingMode::TopToBottomRightToLeft),
        "tb-lr" => Some(WritingMode::TopToBottomLeftToRight),
        _ => None,
    }
}

// Read every line the decoration lists; an unknown word discards the value.
fn read_decoration_lines(input_value: &str) -> Option<DecorationLines> {
    let mut lines = DecorationLines::default();
    for word in input_value.split_whitespace() {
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
fn read_vertical_align(input_value: &str) -> Option<VerticalAlign> {
    match input_value {
        "baseline" => Some(VerticalAlign::Baseline),
        "super" => Some(VerticalAlign::Superscript),
        "sub" => Some(VerticalAlign::Subscript),
        "top" | "text-top" => Some(VerticalAlign::Top),
        "middle" => Some(VerticalAlign::Middle),
        "bottom" | "text-bottom" => Some(VerticalAlign::Bottom),
        _ => input_value
            .strip_suffix('%')?
            .trim()
            .parse()
            .ok()
            .map(VerticalAlign::Percent),
    }
}
