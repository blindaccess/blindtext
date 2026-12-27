use std::fmt::{self, Write};

use domain::{CharacterFormat, DecorationLines, LineHeight, VerticalAlign, WritingMode};

use super::FormatSpeech;
use crate::language::SessionLanguage;

// Say the paragraph and line attributes that changed, or every reported one on request.
pub(super) fn write_paragraph(
    speech: &mut FormatSpeech<'_, impl Write>,
    current_item: &CharacterFormat,
    previous: Option<&CharacterFormat>,
) -> fmt::Result {
    let language = speech.language;
    let style = Some(current_item.paragraph.style_name.as_str()).filter(|name| !name.is_empty());
    let previous_style = previous
        .map(|format| format.paragraph.style_name.as_str())
        .filter(|name| !name.is_empty());
    speech.changed_text(
        language.text("Estilo de párrafo", "Paragraph style"),
        style,
        previous_style,
    )?;
    write_line_height(speech, current_item, previous)?;
    speech.changed_text(
        language.text("Modo de escritura", "Writing mode"),
        current_item
            .paragraph
            .writing_mode
            .map(|mode| name_writing_mode(mode, language)),
        previous
            .and_then(|format| format.paragraph.writing_mode)
            .map(|mode| name_writing_mode(mode, language)),
    )?;
    write_decoration_lines(speech, current_item, previous)?;
    write_vertical_align(speech, current_item, previous)
}

// Say the vertical alignment by keyword or by the percent the run is moved.
fn write_vertical_align(
    speech: &mut FormatSpeech<'_, impl Write>,
    current_item: &CharacterFormat,
    previous: Option<&CharacterFormat>,
) -> fmt::Result {
    let current = current_item.composition.vertical_align;
    if current == previous.and_then(|format| format.composition.vertical_align) {
        return Ok(());
    }
    let language = speech.language;
    speech.label(language.text("Alineación vertical", "Vertical alignment"))?;
    match current {
        Some(VerticalAlign::Percent(percent)) => {
            let direction = if percent < 0 {
                language.text("bajada", "lowered")
            } else {
                language.text("elevada", "raised")
            };
            let amount = percent.unsigned_abs();
            let unit = language.text("por ciento", "percent");
            write!(speech.output, "{direction} {amount} {unit}")
        }
        Some(align) => speech
            .output
            .write_str(name_vertical_align(align, language)),
        None => speech.output.write_str(speech.not_reported()),
    }
}

// Say the line height in percent or millimetres with the decimal mark of the language.
fn write_line_height(
    speech: &mut FormatSpeech<'_, impl Write>,
    current_item: &CharacterFormat,
    previous: Option<&CharacterFormat>,
) -> fmt::Result {
    let current = current_item.paragraph.line_height;
    if current == previous.and_then(|format| format.paragraph.line_height) {
        return Ok(());
    }
    let language = speech.language;
    speech.label(language.text("Interlineado", "Line height"))?;
    match current {
        Some(LineHeight::Percent(percent)) => {
            write!(
                speech.output,
                "{percent} {}",
                language.text("por ciento", "percent")
            )
        }
        Some(LineHeight::TenthsOfMillimetre(tenths)) => {
            let mark = language.text(",", ".");
            let unit = language.text("milímetros", "millimetres");
            write!(speech.output, "{}{mark}{} {unit}", tenths / 10, tenths % 10)
        }
        None => speech.output.write_str(speech.not_reported()),
    }
}

// Say each line the decoration draws, or none.
fn write_decoration_lines(
    speech: &mut FormatSpeech<'_, impl Write>,
    current_item: &CharacterFormat,
    previous: Option<&CharacterFormat>,
) -> fmt::Result {
    let current = current_item.composition.decoration_lines;
    if current == previous.and_then(|format| format.composition.decoration_lines) {
        return Ok(());
    }
    let language = speech.language;
    speech.label(language.text("Líneas del texto", "Text decoration"))?;
    let Some(lines) = current else {
        return speech.output.write_str(speech.not_reported());
    };
    let names = decoration_names(lines, language);
    let mut drawn = names.iter().flatten().peekable();
    if drawn.peek().is_none() {
        return speech.output.write_str(language.text("ninguna", "none"));
    }
    for (index, name) in drawn.enumerate() {
        if index > 0 {
            speech.output.write_str(", ")?;
        }
        speech.output.write_str(name)?;
    }
    Ok(())
}

// Name the lines in a fixed order.
fn decoration_names(
    lines: DecorationLines,
    language: SessionLanguage,
) -> [Option<&'static str>; 4] {
    [
        lines
            .underline
            .then(|| language.text("subrayado", "underline")),
        lines
            .overline
            .then(|| language.text("sobrerrayado", "overline")),
        lines
            .line_through
            .then(|| language.text("tachado", "line through")),
        lines.blink.then(|| language.text("parpadeo", "blink")),
    ]
}

// Name the writing direction of the paragraph.
const fn name_writing_mode(mode: WritingMode, language: SessionLanguage) -> &'static str {
    match mode {
        WritingMode::LeftToRightTopToBottom => language.text(
            "de izquierda a derecha y de arriba abajo",
            "left to right, top to bottom",
        ),
        WritingMode::RightToLeftTopToBottom => language.text(
            "de derecha a izquierda y de arriba abajo",
            "right to left, top to bottom",
        ),
        WritingMode::TopToBottomRightToLeft => language.text(
            "vertical, de derecha a izquierda",
            "top to bottom, right to left",
        ),
        WritingMode::TopToBottomLeftToRight => language.text(
            "vertical, de izquierda a derecha",
            "top to bottom, left to right",
        ),
    }
}

// Name the vertical alignment of the run.
const fn name_vertical_align(align: VerticalAlign, language: SessionLanguage) -> &'static str {
    match align {
        VerticalAlign::Baseline => language.text("línea base", "baseline"),
        VerticalAlign::Superscript => language.text("superíndice", "superscript"),
        VerticalAlign::Subscript => language.text("subíndice", "subscript"),
        VerticalAlign::Top => language.text("arriba", "top"),
        VerticalAlign::Middle => language.text("al medio", "middle"),
        VerticalAlign::Bottom => language.text("abajo", "bottom"),
        VerticalAlign::Percent(_) => language.text("desplazada", "shifted"),
    }
}
