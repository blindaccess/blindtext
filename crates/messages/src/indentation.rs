use std::fmt::{self, Write};

use crate::{
    language::SessionLanguage, numbers::write_amount_masculine, write_code_text, write_reader_text,
};

const MAXIMUM_GROUPS: usize = 8;

/// Announces the initial indentation and the content of a line.
///
/// # Errors
/// The destination could not complete the write.
pub fn write_line_with_indentation(
    destination: &mut impl Write,
    text_line: &str,
    language: SessionLanguage,
) -> fmt::Result {
    write_line_using(destination, text_line, language, write_reader_text)
}

/// Announce indentation and the literal syntax of a code line.
/// # Errors
/// Returns the destination writer's error.
pub fn write_code_line_with_indentation(
    destination: &mut impl Write,
    text_line: &str,
    language: SessionLanguage,
) -> fmt::Result {
    write_line_using(destination, text_line, language, write_code_text)
}

// Share indentation speech between ordinary text and code.
fn write_line_using<W: Write>(
    destination: &mut W,
    text_line: &str,
    language: SessionLanguage,
    write_content: impl Fn(&mut W, &str, SessionLanguage) -> fmt::Result,
) -> fmt::Result {
    let spoken_text = text_line.trim_start_matches([' ', '\t']);
    let length = text_line.len() - spoken_text.len();
    if length != 0 {
        write_indentation(destination, &text_line.as_bytes()[..length], language)?;
        destination.write_str(". ")?;
    }
    if spoken_text.trim().is_empty() {
        return destination.write_str(language.text("En blanco", "Blank"));
    }
    write_content(destination, spoken_text, language)
}

fn write_indentation(
    destination: &mut impl Write,
    indentation: &[u8],
    language: SessionLanguage,
) -> fmt::Result {
    destination.write_str(language.text("Sangría, ", "Indentation, "))?;
    write_groups(destination, indentation, language)
}

/// Say how many blanks a text of only blanks has, because their signs have no sound.
pub(crate) fn write_blanks(
    destination: &mut impl Write,
    blanks: &str,
    language: SessionLanguage,
) -> fmt::Result {
    if blanks.bytes().all(|byte| matches!(byte, b' ' | b'\t')) {
        return write_groups(destination, blanks.as_bytes(), language);
    }
    destination.write_str(language.text("espacio en blanco", "white space"))
}

// Count the spaces and the tabs in the order in which they appear.
fn write_groups(
    destination: &mut impl Write,
    blanks: &[u8],
    language: SessionLanguage,
) -> fmt::Result {
    for (item_index, object_group) in blanks
        .chunk_by(|one, other_item| one == other_item)
        .enumerate()
    {
        if item_index == MAXIMUM_GROUPS {
            return destination.write_str(language.text(", y más", ", and more"));
        }
        if item_index != 0 {
            destination.write_str(", ")?;
        }
        write_group(destination, object_group, language)?;
    }
    Ok(())
}

fn write_group(
    destination: &mut impl Write,
    object_group: &[u8],
    language: SessionLanguage,
) -> fmt::Result {
    let (spanish, english) = match (object_group.first(), object_group.len()) {
        (Some(b'\t'), 1) => (" tabulador", " tab"),
        (Some(b'\t'), _) => (" tabuladores", " tabs"),
        (_, 1) => (" espacio", " space"),
        (_, _) => (" espacios", " spaces"),
    };
    match language {
        SessionLanguage::Spanish => write_amount_masculine(
            u64::try_from(object_group.len()).map_err(|_| fmt::Error)?,
            destination,
        )?,
        SessionLanguage::English => write!(destination, "{}", object_group.len())?,
    }
    destination.write_str(language.text(spanish, english))
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn phrase(text_line: &str) -> String {
        let mut output_result = String::new();
        write_line_with_indentation(&mut output_result, text_line, SessionLanguage::Spanish)
            .unwrap();
        output_result
    }

    #[test]
    fn announces_spaces_and_tabs_in_order() {
        assert_eq!(
            phrase("  \t \t\tfin"),
            "Sangría, dos espacios, un tabulador, un espacio, dos tabuladores. fin"
        );
    }

    #[test]
    fn english_indentation_leaves_application_text_for_the_voice() {
        let mut text = String::new();
        write_line_with_indentation(&mut text, " \t\tTake 5 km", SessionLanguage::English).unwrap();
        assert_eq!(text, "Indentation, 1 space, 2 tabs. Take 5 km");
    }

    // Code formatting keeps the user's indentation choice.
    #[test]
    fn programming_line_keeps_indentation() {
        let mut output = String::new();
        write_code_line_with_indentation(&mut output, "  itemCount++;", SessionLanguage::English)
            .unwrap();
        assert_eq!(
            output,
            "Indentation, 2 spaces. item Count plus plus semicolon"
        );
    }

    #[test]
    fn preserves_normal_line_and_identifies_indented_blank_line() {
        assert_eq!(phrase("línea normal"), "línea normal");
        assert_eq!(phrase("   "), "Sangría, tres espacios. En blanco");
        assert_eq!(phrase("\u{a0}"), "En blanco");
    }

    #[test]
    fn bounds_toggles_without_losing_content() {
        let text_line = " \t".repeat(MAXIMUM_GROUPS) + "fin";
        let phrase = phrase(&text_line);
        assert_eq!(phrase.matches("un espacio").count(), MAXIMUM_GROUPS / 2);
        assert_eq!(phrase.matches("un tabulador").count(), MAXIMUM_GROUPS / 2);
        assert!(phrase.ends_with(", y más. fin"));
    }
}
