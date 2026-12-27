//! Brief phrases to announce selection changes while editing.

use std::fmt::{self, Write};

use domain::ChangeSelectionText;

use crate::clipboard::text_shortened;
use crate::lexicon::{OBJECT, object_name};
use crate::{language::SessionLanguage, write_character_in, write_reader_text};

/// Says the added fragment when available, and how many characters were deselected.
///
/// # Errors
/// Propagates the buffer write error.
pub fn write_selection_change(
    destination: &mut impl Write,
    change_event: ChangeSelectionText,
    contents_value: &str,
    language: SessionLanguage,
) -> fmt::Result {
    if change_event.addition_items > 0 {
        write_added(
            destination,
            change_event.addition_items,
            contents_value,
            language,
        )?;
    }
    if change_event.withdrawn > 0 {
        if change_event.addition_items > 0 {
            // A text that already ends a sentence needs no other point.
            let is_closed = contents_value
                .trim_end()
                .ends_with(['.', '!', '?', '…', ':']);
            destination.write_str(if is_closed { " " } else { ". " })?;
        }
        match change_event.withdrawn {
            1 => destination.write_str(language.text(
                "Un carácter fuera de la selección",
                "One character deselected",
            ))?,
            quantity => write!(
                destination,
                "{quantity} {}",
                language.text("caracteres fuera de la selección", "characters deselected")
            )?,
        }
    }
    Ok(())
}

/// What is known of the selection when the user asks for it.
#[derive(Clone, Copy)]
pub enum CurrentSelection<'a> {
    Nothing,
    /// Its text, how many characters it has and whether some of them are missing.
    Text {
        content: &'a str,
        quantity: usize,
        shortened: bool,
    },
    /// Several apart from one another.
    Several(u32),
    /// It goes through more objects than what can be read.
    TooLong,
    Unavailable,
}

/// Says the focus selection, on request, or why it cannot be said.
///
/// # Errors
/// Propagates the buffer write error.
pub fn write_selection_current(
    destination: &mut impl Write,
    selection: CurrentSelection<'_>,
    language: SessionLanguage,
) -> fmt::Result {
    match selection {
        CurrentSelection::Text {
            content,
            quantity,
            shortened,
        } => {
            write_added(destination, quantity, content, language)?;
            if shortened {
                destination.write_str(text_shortened(language))?;
            }
            Ok(())
        }
        CurrentSelection::Several(quantity) => write_fragments(destination, quantity, language),
        CurrentSelection::TooLong => write_selection_document(destination, 1, language),
        CurrentSelection::Nothing => {
            destination.write_str(language.text("Sin selección", "No selection"))
        }
        CurrentSelection::Unavailable => destination.write_str(language.text(
            "No se pudo leer la selección",
            "The selection could not be read",
        )),
    }
}

fn write_added(
    destination: &mut impl Write,
    quantity: usize,
    contents_value: &str,
    language: SessionLanguage,
) -> fmt::Result {
    let prefix = language.text("Seleccionado, ", "Selected, ");
    if let (Some(character), None) = (contents_value.chars().next(), contents_value.chars().nth(1))
    {
        destination.write_str(prefix)?;
        return write_character_in(destination, character, language);
    }
    // The line breaks around the text say nothing.
    let text = contents_value.trim();
    if !text.is_empty() {
        destination.write_str(prefix)?;
        return write_with_objects(destination, text, language);
    }
    match quantity {
        1 => destination
            .write_str(language.text("Un carácter seleccionado", "One character selected")),
        quantity => write!(
            destination,
            "{quantity} {}",
            language.text("caracteres seleccionados", "characters selected")
        ),
    }
}

// Read a text and name each object whose own text is not known, so that nothing seems to be missing.
fn write_with_objects(
    destination: &mut impl Write,
    text: &str,
    language: SessionLanguage,
) -> fmt::Result {
    let mut separator = "";
    for (index, piece) in text.split(OBJECT).enumerate() {
        if index > 0 {
            write!(destination, "{separator}{}", object_name(language))?;
            separator = ", ";
        }
        let piece = piece.trim();
        if !piece.is_empty() {
            destination.write_str(separator)?;
            write_reader_text(destination, piece, language)?;
            separator = ", ";
        }
    }
    Ok(())
}

/// Summarizes a selection without reading the text of several fragments.
///
/// # Errors
/// Propagates the buffer write error.
pub fn write_fragments(
    destination: &mut impl Write,
    quantity: u32,
    language: SessionLanguage,
) -> fmt::Result {
    match quantity {
        0 => write_selection_removed(destination, language),
        1 => destination
            .write_str(language.text("Un fragmento seleccionado", "One fragment selected")),
        quantity => write!(
            destination,
            "{quantity} {}",
            language.text("fragmentos seleccionados", "fragments selected")
        ),
    }
}

/// Summarizes how many selections cross an object's boundaries.
///
/// # Errors
/// Propagates the buffer write error.
pub fn write_selection_document(
    destination: &mut impl Write,
    quantity: u32,
    language: SessionLanguage,
) -> fmt::Result {
    match quantity {
        0 => write_selection_removed(destination, language),
        1 => destination.write_str(language.text(
            "Selección entre varios objetos",
            "Selection across multiple objects",
        )),
        quantity => write!(
            destination,
            "{quantity} {}",
            language.text(
                "selecciones entre varios objetos",
                "selections across multiple objects"
            )
        ),
    }
}

fn write_selection_removed(destination: &mut impl Write, language: SessionLanguage) -> fmt::Result {
    destination.write_str(language.text("Selección quitada", "Selection cleared"))
}

#[cfg(test)]
mod test_suite {
    use domain::ChangeSelectionText;

    use super::{CurrentSelection, write_selection_change, write_selection_current};
    use crate::language::SessionLanguage;

    // What was added and what was left out are two sentences.
    #[test]
    fn separates_the_two_parts_of_a_change() {
        let change = ChangeSelectionText {
            addition_items: 4,
            withdrawn: 1,
            fragment_added: None,
        };
        for (text, expected) in [
            (
                "tres",
                "Seleccionado, tres. Un carácter fuera de la selección",
            ),
            (
                "dos.",
                "Seleccionado, dos. Un carácter fuera de la selección",
            ),
        ] {
            let mut output = String::new();
            write_selection_change(&mut output, change, text, SessionLanguage::Spanish).unwrap();
            assert_eq!(output, expected);
        }
    }

    // Read the selection on request, and say when there is none.
    #[test]
    fn says_the_current_selection() {
        let text = |content, quantity, shortened| CurrentSelection::Text {
            content,
            quantity,
            shortened,
        };
        for (selection, expected) in [
            (text("rdoba", 5, false), "Seleccionado, rdoba"),
            (text("\nuno\ndos\n", 9, false), "Seleccionado, uno\ndos"),
            (
                text("uno", 900, true),
                "Seleccionado, uno. Texto recortado.",
            ),
            (text("", 1, false), "Un carácter seleccionado"),
            (CurrentSelection::Nothing, "Sin selección"),
            (CurrentSelection::Several(2), "2 fragmentos seleccionados"),
            (CurrentSelection::TooLong, "Selección entre varios objetos"),
            (
                CurrentSelection::Unavailable,
                "No se pudo leer la selección",
            ),
        ] {
            let mut output = String::new();
            write_selection_current(&mut output, selection, SessionLanguage::Spanish).unwrap();
            assert_eq!(output, expected);
        }
    }
}
