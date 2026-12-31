use std::fmt::{self, Write};

use domain::{
    CharacterColor, CharacterFormat, CharacterLanguage, CharacterTypography, FontStyle,
    StrikeThrough, TextDecoration, UnderlineStyle,
};

use crate::language::SessionLanguage;

mod composition;
mod paragraph;

#[must_use]
pub const fn unavailable(language: SessionLanguage) -> &'static str {
    language.text(
        "Formato del carácter no disponible.",
        "Character formatting is unavailable.",
    )
}

/// Writes the character format in the reader's language. With a previous one it writes what
/// changed, which may be nothing.
///
/// # Errors
/// Returns the first error from the destination writer.
pub fn write_character_format(
    output: &mut impl Write,
    format: &CharacterFormat,
    previous: Option<&CharacterFormat>,
    language: SessionLanguage,
) -> fmt::Result {
    let mut speech = FormatSpeech {
        output,
        language,
        has_field: false,
    };
    speech.typography(&format.typography, previous.map(|f| &f.typography))?;
    speech.decoration(
        format.decoration,
        previous.map_or_else(TextDecoration::default, |f| f.decoration),
    )?;
    speech.color(
        language.text("Color de fondo", "Background color"),
        format.colors.background,
        previous.and_then(|f| f.colors.background),
    )?;
    speech.color(
        language.text("Color de primer plano", "Foreground color"),
        format.colors.first_flat,
        previous.and_then(|f| f.colors.first_flat),
    )?;
    speech.changed_text(
        language.text("Idioma", "Language"),
        format
            .language
            .as_ref()
            .map(CharacterLanguage::accessible_label),
        previous.and_then(|f| f.language.as_ref().map(CharacterLanguage::accessible_label)),
    )?;
    let previous_layout = previous.map_or_else(Default::default, |f| f.composition);
    for (label, (current, previous)) in
        composition::attributes(format.composition, previous_layout, language)
    {
        speech.changed_text(label, current, previous)?;
    }
    composition::write_dimensions(&mut speech, format, previous)?;
    speech.close(previous.is_some())
}

// Tracks the separator and language shared by all attribute announcements.
struct FormatSpeech<'a, W> {
    output: &'a mut W,
    language: SessionLanguage,
    has_field: bool,
}

impl<W: Write> FormatSpeech<'_, W> {
    // End what was written. A difference may have no words, such as another way of telling the same
    // spelling mistake.
    fn close(self, compares: bool) -> fmt::Result {
        if self.has_field {
            return self.output.write_char('.');
        }
        if compares {
            return Ok(());
        }
        self.output.write_str(self.language.text(
            "La aplicación no informa el formato del carácter.",
            "The application does not report character formatting.",
        ))
    }

    fn label(&mut self, label: &str) -> fmt::Result {
        if self.has_field {
            self.output.write_str(". ")?;
        }
        self.has_field = true;
        write!(self.output, "{label}, ")
    }

    fn changed_text(
        &mut self,
        label: &str,
        current: Option<&str>,
        previous: Option<&str>,
    ) -> fmt::Result {
        if current != previous {
            self.label(label)?;
            self.output
                .write_str(current.unwrap_or_else(|| self.not_reported()))?;
        }
        Ok(())
    }

    fn number(&mut self, value: f64) -> fmt::Result {
        crate::write_control_value(self.output, value, self.language)
    }

    const fn not_reported(&self) -> &'static str {
        self.language.text("no informado", "not reported")
    }

    // Report changed colors with their component values.
    fn color(
        &mut self,
        label: &str,
        current: Option<CharacterColor>,
        previous: Option<CharacterColor>,
    ) -> fmt::Result {
        if current == previous {
            return Ok(());
        }
        self.label(label)?;
        match current {
            Some(color) => match self.language {
                SessionLanguage::Spanish => write!(
                    self.output,
                    "rojo {}, verde {}, azul {}",
                    color.red, color.green, color.blue
                ),
                SessionLanguage::English => write!(
                    self.output,
                    "red {}, green {}, blue {}",
                    color.red, color.green, color.blue
                ),
            },
            None => self.output.write_str(self.not_reported()),
        }
    }

    // Report the typography as independent parts, also those that are not told any more.
    fn typography(
        &mut self,
        format: &CharacterTypography,
        previous: Option<&CharacterTypography>,
    ) -> fmt::Result {
        self.font_and_size(format, previous)?;
        self.scale(format.scale_extent, previous.and_then(|p| p.scale_extent))?;
        self.weight_and_style(format, previous)
    }

    // Name a part that was told before and is missing now.
    fn missing(&mut self, label: &str, was_told: Option<bool>) -> fmt::Result {
        if was_told == Some(true) {
            self.label(label)?;
            self.output.write_str(self.not_reported())?;
        }
        Ok(())
    }

    fn font_and_size(
        &mut self,
        format: &CharacterTypography,
        previous: Option<&CharacterTypography>,
    ) -> fmt::Result {
        let language = self.language;
        let label = language.text("Fuente", "Font");
        if previous.is_some_and(|p| p.family == format.family) {
            // what goes on being the same is no news
        } else if format.family.is_empty() {
            self.missing(label, previous.map(|p| !p.family.is_empty()))?;
        } else {
            self.label(label)?;
            self.output.write_str(format.family.as_str())?;
        }
        let label = language.text("Tamaño en puntos", "Size in points");
        let Some(size) = format.size_in_points else {
            return self.missing(label, previous.map(|p| p.size_in_points.is_some()));
        };
        if previous.is_some_and(|p| p.size_in_points == Some(size)) {
            return Ok(());
        }
        self.label(label)?;
        self.number(size)
    }

    fn scale(&mut self, current: Option<f64>, previous: Option<f64>) -> fmt::Result {
        if current == previous {
            return Ok(());
        }
        self.label(self.language.text("Escala tipográfica", "Font scale"))?;
        match current {
            Some(scale) => self.number(scale),
            None => self.output.write_str(self.not_reported()),
        }
    }

    fn weight_and_style(
        &mut self,
        format: &CharacterTypography,
        previous: Option<&CharacterTypography>,
    ) -> fmt::Result {
        let language = self.language;
        let label = language.text("Peso", "Weight");
        if previous.is_some_and(|p| p.weight == format.weight) {
            // the same weight goes on
        } else if let Some(weight) = format.weight {
            self.label(label)?;
            match weight {
                400 => self.output.write_str("normal"),
                700 => self.output.write_str(language.text("negrita", "bold")),
                _ => write!(self.output, "{weight}"),
            }?;
        } else {
            self.missing(label, previous.map(|p| p.weight.is_some()))?;
        }
        let label = language.text("Estilo", "Style");
        let Some(style) = format.style else {
            return self.missing(label, previous.map(|p| p.style.is_some()));
        };
        if previous.is_some_and(|p| p.style == Some(style)) {
            return Ok(());
        }
        self.label(label)?;
        self.output.write_str(style_name(style, language))
    }

    // Report the presence or removal of an underline or strikethrough.
    fn decoration(&mut self, current: TextDecoration, previous: TextDecoration) -> fmt::Result {
        let language = self.language;
        if current.underline != previous.underline {
            self.label(language.text("Subrayado", "Underline"))?;
            self.output
                .write_str(underline_name(current.underline, language))?;
        }
        self.strike(current.strike, previous.strike)
    }

    // Report where a line that crosses the text out begins and ends.
    fn strike(&mut self, current: StrikeThrough, previous: StrikeThrough) -> fmt::Result {
        let language = self.language;
        let strike = match current {
            _ if current == previous => None,
            StrikeThrough::Yes => Some(language.text("sí", "yes")),
            StrikeThrough::No => Some("no"),
            StrikeThrough::Unknown => None,
        };
        if let Some(strike) = strike {
            self.label(language.text("Tachado", "Strikethrough"))?;
            self.output.write_str(strike)?;
        }
        Ok(())
    }
}

fn underline_name(underline: Option<UnderlineStyle>, language: SessionLanguage) -> &'static str {
    match underline {
        Some(UnderlineStyle::Simple) => language.text("simple", "single"),
        Some(UnderlineStyle::Double) => language.text("doble", "double"),
        Some(UnderlineStyle::Low) => language.text("bajo", "low"),
        Some(UnderlineStyle::Error) => language.text("de error", "error"),
        Some(UnderlineStyle::Other) => language.text("de otro tipo", "of another kind"),
        None => language.text("ninguno", "none"),
    }
}

fn style_name(style: FontStyle, language: SessionLanguage) -> &'static str {
    match style {
        FontStyle::Normal => "normal",
        FontStyle::Italic => language.text("cursiva", "italic"),
        FontStyle::Oblique => language.text("oblicua", "oblique"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{CharacterValidity, FontEffect};

    // The line ends where its text ends, and an answer that nobody understands is not told.
    #[test]
    fn a_strike_is_told_when_it_begins_and_when_it_ends() {
        let of_strike = |strike| {
            let mut format = CharacterFormat::default();
            format.decoration.strike = strike;
            format
        };
        let told = |current, previous| {
            let mut output = String::new();
            let (current, previous) = (of_strike(current), of_strike(previous));
            let language = SessionLanguage::Spanish;
            write_character_format(&mut output, &current, Some(&previous), language).unwrap();
            output
        };
        assert_eq!(told(StrikeThrough::Yes, StrikeThrough::No), "Tachado, sí.");
        assert_eq!(told(StrikeThrough::No, StrikeThrough::Yes), "Tachado, no.");
        assert_eq!(told(StrikeThrough::Unknown, StrikeThrough::No), "");
    }

    // Only what changes is told, although the rest of the format is also there.
    #[test]
    fn what_goes_on_being_the_same_is_not_told() {
        let of_weight = |weight| {
            let mut format = CharacterFormat::default();
            std::fmt::Write::write_str(&mut format.typography.family, "Sans").unwrap();
            format.typography.weight = Some(weight);
            format.typography.size_in_points = Some(12.0);
            format
        };
        let (before, bold) = (of_weight(400), of_weight(700));
        let told = |current: &CharacterFormat, previous| {
            let mut output = String::new();
            let language = SessionLanguage::Spanish;
            write_character_format(&mut output, current, previous, language).unwrap();
            output
        };
        assert_eq!(told(&before, Some(&before)), "");
        assert_eq!(told(&bold, Some(&before)), "Peso, negrita.");
        assert!(told(&bold, None).contains("Sans"));
    }

    // Read the marker on request and announce entering and leaving the run.
    #[test]
    fn presents_spelling_on_request_and_when_the_marker_changes() {
        let unmarked = CharacterFormat::default();
        let mut marked = CharacterFormat::default();
        marked.composition.misspelled = true;
        for (language, mark, absent) in [
            (
                SessionLanguage::Spanish,
                "Ortografía, incorrecta.",
                "Ortografía, no informado.",
            ),
            (
                SessionLanguage::English,
                "Spelling, misspelled.",
                "Spelling, not reported.",
            ),
        ] {
            for (current, previous, expected) in [
                (&marked, None, mark),
                (&marked, Some(&unmarked), mark),
                (&unmarked, Some(&marked), absent),
            ] {
                let mut output = String::new();
                write_character_format(&mut output, current, previous, language).unwrap();
                assert_eq!(output, expected);
            }
        }
    }

    // A letter that only stops telling its font still has the rest of its format.
    #[test]
    fn names_the_part_that_is_not_told_any_more() {
        let spanish = || CharacterFormat {
            language: CharacterLanguage::of_label("es"),
            ..CharacterFormat::default()
        };
        let (current, mut previous) = (spanish(), spanish());
        let _ = previous.typography.family.write_str("Sans");
        previous.typography.weight = Some(700);
        let mut output = String::new();
        let language = SessionLanguage::English;
        write_character_format(&mut output, &current, Some(&previous), language).unwrap();
        assert_eq!(output, "Font, not reported. Weight, not reported.");
    }

    // Providers can expose the same error in both attributes.
    #[test]
    fn avoids_announcing_the_same_spelling_error_twice() {
        let mut marked = CharacterFormat::default();
        marked.composition.misspelled = true;
        marked.composition.validity_state = Some(CharacterValidity::SpellingError);
        let mut output = String::new();
        write_character_format(&mut output, &marked, None, SessionLanguage::Spanish).unwrap();
        assert_eq!(output, "Validez del texto, error ortográfico.");
    }

    // The mistake goes on while one of its two marks stays, and ends once.
    #[test]
    fn a_mistake_that_goes_on_is_not_told_again() {
        let mistake = |misspelled, validity_state| {
            let mut format = CharacterFormat::default();
            format.composition.misspelled = misspelled;
            format.composition.validity_state = validity_state;
            format
        };
        let spelling = Some(CharacterValidity::SpellingError);
        let told = |current: &CharacterFormat, previous| {
            let mut output = String::new();
            let language = SessionLanguage::Spanish;
            write_character_format(&mut output, current, Some(previous), language).unwrap();
            output
        };
        let (mark, both, validity) = (
            mistake(true, None),
            mistake(true, spelling),
            mistake(false, spelling),
        );
        for (current, previous) in [(&both, &mark), (&mark, &both), (&validity, &mark)] {
            assert_eq!(told(current, previous), "");
        }
        let end = told(&CharacterFormat::default(), &both);
        assert_eq!(end, "Validez del texto, no informado.");
    }

    // Announce an applied effect on request and the explicit removal on navigation.
    #[test]
    fn presents_font_effect_and_shadow_in_both_languages() {
        let mut marked = CharacterFormat::default();
        marked.composition.font_effect = Some(FontEffect::Embossed);
        marked.composition.text_shadow = Some(true);
        let mut cleared = CharacterFormat::default();
        cleared.composition.font_effect = Some(FontEffect::None);
        cleared.composition.text_shadow = Some(false);
        for (language, applied, removed) in [
            (
                SessionLanguage::Spanish,
                "Efecto tipográfico, relieve. Sombra del texto, negra.",
                "Efecto tipográfico, ninguno. Sombra del texto, ninguna.",
            ),
            (
                SessionLanguage::English,
                "Font effect, embossed. Text shadow, black.",
                "Font effect, none. Text shadow, none.",
            ),
        ] {
            let mut output = String::new();
            write_character_format(&mut output, &marked, None, language).unwrap();
            assert_eq!(output, applied);
            output.clear();
            write_character_format(&mut output, &cleared, Some(&marked), language).unwrap();
            assert_eq!(output, removed);
        }
    }

    // Use localized numbers and announce the return to zero degrees.
    #[test]
    fn presents_rotation_on_request_and_when_the_angle_changes() {
        let mut turned = CharacterFormat::default();
        turned.typography.rotation_degrees = Some(90.0);
        let mut straight = CharacterFormat::default();
        straight.typography.rotation_degrees = Some(0.0);
        for (language, marked, cleared) in [
            (
                SessionLanguage::Spanish,
                "Rotación del texto, 90 grados.",
                "Rotación del texto, 0 grados.",
            ),
            (
                SessionLanguage::English,
                "Text rotation, 90 degrees.",
                "Text rotation, 0 degrees.",
            ),
        ] {
            let mut output = String::new();
            write_character_format(&mut output, &turned, None, language).unwrap();
            assert_eq!(output, marked);
            output.clear();
            write_character_format(&mut output, &straight, Some(&turned), language).unwrap();
            assert_eq!(output, cleared);
        }
    }

    #[test]
    fn reads_format_differences_in_both_session_languages() {
        let mut previous = CharacterFormat::default();
        previous.decoration.underline = Some(UnderlineStyle::Simple);
        let mut current = CharacterFormat::default();
        current.typography.size_in_points = Some(3.5);
        current.typography.weight = Some(700);
        current.typography.style = Some(FontStyle::Italic);
        current.composition.editable = Some(true);
        for (language, expected) in [
            (
                SessionLanguage::Spanish,
                "Tamaño en puntos, 3,5. Peso, negrita. Estilo, cursiva. Subrayado, ninguno. Editable, sí.",
            ),
            (
                SessionLanguage::English,
                "Size in points, 3.5. Weight, bold. Style, italic. Underline, none. Editable, yes.",
            ),
        ] {
            let mut output = String::new();
            write_character_format(&mut output, &current, Some(&previous), language).unwrap();
            assert_eq!(output, expected);
        }
    }

    // Read both stipple flags on request in the two languages.
    #[test]
    fn presents_background_and_foreground_stipple() {
        let mut marked = CharacterFormat::default();
        marked.composition.background_stipple = Some(true);
        marked.composition.foreground_stipple = Some(false);
        for (language, expected) in [
            (
                SessionLanguage::Spanish,
                "Fondo con trama, sí. Texto con trama, no.",
            ),
            (
                SessionLanguage::English,
                "Background stipple, yes. Foreground stipple, no.",
            ),
        ] {
            let mut output = String::new();
            write_character_format(&mut output, &marked, None, language).unwrap();
            assert_eq!(output, expected);
        }
    }

    // Read the Writer paragraph attributes on request in both languages.
    #[test]
    fn presents_paragraph_and_line_attributes() {
        use domain::{DecorationLines, LineHeight, VerticalAlign, WritingMode};

        let mut marked = CharacterFormat::default();
        marked.paragraph.style_name.write_str("Text Body").unwrap();
        marked.paragraph.line_height = Some(LineHeight::TenthsOfMillimetre(42));
        marked.paragraph.writing_mode = Some(WritingMode::LeftToRightTopToBottom);
        marked.composition.decoration_lines = Some(DecorationLines {
            overline: true,
            line_through: true,
            ..DecorationLines::default()
        });
        marked.composition.vertical_align = Some(VerticalAlign::Superscript);
        for (language, expected) in [
            (
                SessionLanguage::Spanish,
                "Estilo de párrafo, Text Body. Interlineado, 4,2 milímetros. Modo de escritura, de izquierda a derecha y de arriba abajo. Líneas del texto, sobrerrayado, tachado. Alineación vertical, superíndice.",
            ),
            (
                SessionLanguage::English,
                "Paragraph style, Text Body. Line height, 4.2 millimetres. Writing mode, left to right, top to bottom. Text decoration, overline, line through. Vertical alignment, superscript.",
            ),
        ] {
            let mut output = String::new();
            write_character_format(&mut output, &marked, None, language).unwrap();
            assert_eq!(output, expected);
        }
    }

    // Announce only the line attributes that change when leaving a run.
    #[test]
    fn announces_the_change_of_alignment_and_decoration() {
        use domain::{DecorationLines, LineHeight, VerticalAlign};

        let mut plain = CharacterFormat::default();
        plain.paragraph.line_height = Some(LineHeight::Percent(100));
        plain.composition.decoration_lines = Some(DecorationLines::default());
        plain.composition.vertical_align = Some(VerticalAlign::Baseline);
        let mut raised = CharacterFormat::default();
        raised.paragraph.line_height = Some(LineHeight::Percent(100));
        raised.composition.decoration_lines = Some(DecorationLines {
            underline: true,
            ..DecorationLines::default()
        });
        raised.composition.vertical_align = Some(VerticalAlign::Superscript);
        let mut output = String::new();
        write_character_format(&mut output, &raised, Some(&plain), SessionLanguage::Spanish)
            .unwrap();
        assert_eq!(
            output,
            "Líneas del texto, subrayado. Alineación vertical, superíndice."
        );
        output.clear();
        write_character_format(&mut output, &plain, Some(&raised), SessionLanguage::English)
            .unwrap();
        assert_eq!(
            output,
            "Text decoration, none. Vertical alignment, baseline."
        );
        raised.composition.vertical_align = Some(VerticalAlign::Percent(33));
        output.clear();
        write_character_format(&mut output, &raised, Some(&plain), SessionLanguage::Spanish)
            .unwrap();
        assert_eq!(
            output,
            "Líneas del texto, subrayado. Alineación vertical, elevada 33 por ciento."
        );
    }
}
