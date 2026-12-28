//! Texts of the editing announcements the provider confirmed.

use std::fmt::{self, Write};

use domain::{EditionConfirmed, TextFixed};

use crate::{
    clipboard::text_shortened, indentation::write_blanks, language::SessionLanguage,
    lexicon::is_unseen, write_character_in,
};

/// The text that an edit wrote or removed.
#[derive(Clone, Copy)]
pub struct EditedText<'a> {
    pub content: &'a str,
    /// It was longer than this.
    pub shortened: bool,
}

/// Says what changed when deleting, cutting or pasting.
///
/// # Errors
/// Propagates the writer's error.
pub fn write_edition(
    destination: &mut impl Write,
    revision_edit: EditionConfirmed,
    text: EditedText<'_>,
    language: SessionLanguage,
) -> fmt::Result {
    let spoken_text = sayable(text, language);
    let accessible_label = label_of(revision_edit, spoken_text.is_empty(), language);
    destination.write_str(accessible_label)?;
    if spoken_text.is_empty() {
        return Ok(());
    }
    if !accessible_label.is_empty() {
        destination.write_str(", ")?;
    }
    emit_text(destination, spoken_text, language)?;
    if text.shortened {
        destination.write_str(text_shortened(language))?;
    }
    Ok(())
}

// Name the edit. A deletion is only named when what went away is not said.
const fn label_of(
    edition: EditionConfirmed,
    is_silent: bool,
    language: SessionLanguage,
) -> &'static str {
    match edition {
        EditionConfirmed::Erasure if is_silent => language.text("Texto borrado", "Text deleted"),
        EditionConfirmed::Erasure => "",
        EditionConfirmed::Duplicate => language.text("Copiado", "Copied"),
        EditionConfirmed::Cutoff => language.text("Cortado", "Cut"),
        EditionConfirmed::Stuck => language.text("Pegado", "Pasted"),
    }
}

// What can be said of a text: nothing if it has no words. The blanks that fitted in a shortened one
// would give a false count.
fn sayable(text: EditedText<'_>, language: SessionLanguage) -> &str {
    let is_uncounted = text.shortened && text.content.trim().is_empty();
    if is_uncounted || is_mute(text.content, language) {
        return "";
    }
    text.content
}

// Tell whether a text would be written without any word.
fn is_mute(text: &str, language: SessionLanguage) -> bool {
    let mut characters = text.chars();
    if let (Some(only), None) = (characters.next(), characters.next()) {
        let mut name = TextFixed::<64>::new_item();
        let _ = write_character_in(&mut name, only, language);
        return only.is_control() && name.is_empty();
    }
    let has_no_letter = |character: char| character.is_control() || is_unseen(character);
    !text.trim().is_empty() && text.chars().all(has_no_letter)
}

fn emit_text(
    destination: &mut impl Write,
    spoken_text: &str,
    language: SessionLanguage,
) -> fmt::Result {
    let mut characters = spoken_text.chars();
    if let (Some(first_element), None) = (characters.next(), characters.next()) {
        return write_character_in(destination, first_element, language);
    }
    if spoken_text.trim().is_empty() {
        return write_blanks(destination, spoken_text, language);
    }
    for character in spoken_text.chars() {
        destination.write_char(if character.is_control() {
            ' '
        } else {
            character
        })?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use domain::EditionConfirmed;

    use super::{EditedText, SessionLanguage, write_edition};

    fn write(edition: EditionConfirmed, content: &str, shortened: bool) -> String {
        let mut output = String::new();
        let text = EditedText { content, shortened };
        write_edition(&mut output, edition, text, SessionLanguage::Spanish).unwrap();
        output
    }

    fn phrase(edition: EditionConfirmed, text: &str) -> String {
        write(edition, text, false)
    }

    // What did not fit is never taken for the whole text, nor counted.
    #[test]
    fn a_shortened_text_says_so() {
        use EditionConfirmed::{Erasure, Stuck};
        assert_eq!(
            write(Stuck, "uno dos", true),
            "Pegado, uno dos. Texto recortado."
        );
        assert_eq!(write(Stuck, "   ", true), "Pegado");
        assert_eq!(write(Erasure, "   ", true), "Texto borrado");
    }

    // A deletion always sounds, although the deleted text has no sound of its own.
    #[test]
    fn deleted_blanks_are_counted() {
        for (text, anticipated) in [
            (" ", "espacio"),
            ("    ", "cuatro espacios"),
            (" \t", "un espacio, un tabulador"),
            ("\n\u{a0}", "espacio en blanco"),
            ("sol", "sol"),
            ("", "Texto borrado"),
            ("\u{1b}", "Texto borrado"),
            ("\u{1b}\u{1b}", "Texto borrado"),
            ("\t\u{1b}", "Texto borrado"),
            ("a\u{1b}", "a "),
            ("\u{200b}", "carácter invisible"),
            ("\u{200b}\u{200b}", "Texto borrado"),
            ("\u{200b} ", "Texto borrado"),
        ] {
            assert_eq!(phrase(EditionConfirmed::Erasure, text), anticipated);
        }
        assert_eq!(
            phrase(EditionConfirmed::Cutoff, "  "),
            "Cortado, dos espacios"
        );
    }
}
