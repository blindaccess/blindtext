//! Phrases about clipboard text.

use std::fmt::{self, Write};

use crate::language::SessionLanguage;

/// Result available to the reader.
#[derive(Clone, Copy)]
pub enum ClipboardText<'a> {
    Available { content: &'a str, shortened: bool },
    Unavailable,
}

/// Writes the requested text or reports why it is missing.
///
/// # Errors
/// The destination did not accept the text.
pub fn write_clipboard(
    destination: &mut impl Write,
    text: ClipboardText<'_>,
    language: SessionLanguage,
) -> fmt::Result {
    match text {
        ClipboardText::Available { content, shortened } if !content.trim().is_empty() => {
            destination.write_str(content)?;
            if shortened {
                destination.write_str(text_shortened(language))?;
            }
            Ok(())
        }
        // the text goes on after what was received, so there is something
        ClipboardText::Available {
            shortened: true, ..
        } => {
            destination.write_str(language.text(
                "El comienzo del texto copiado está en blanco",
                "The beginning of the copied text is blank",
            ))?;
            destination.write_str(text_shortened(language))
        }
        ClipboardText::Available { .. } | ClipboardText::Unavailable => {
            destination.write_str(language.text(
                "No hay texto disponible en el portapapeles.",
                "No clipboard text available.",
            ))
        }
    }
}

/// The end of a phrase whose text did not fit.
#[must_use]
pub const fn text_shortened(language: SessionLanguage) -> &'static str {
    language.text(". Texto recortado.", ". Text shortened.")
}

/// Confirmations for copying a review unit.
pub enum ClipboardEditNotice {
    NothingReviewed,
    InProgress,
    Copied,
    Appended,
    Unavailable,
}

impl ClipboardEditNotice {
    /// Returns the confirmation in the reader's language.
    #[must_use]
    pub const fn text(self, language: SessionLanguage) -> &'static str {
        let (spanish, english) = match self {
            Self::NothingReviewed => (
                "No hay texto revisado para copiar.",
                "No reviewed text to copy.",
            ),
            Self::InProgress => (
                "Copia al portapapeles en curso.",
                "Clipboard copy in progress.",
            ),
            Self::Copied => ("Copiado al portapapeles.", "Copied to clipboard."),
            Self::Appended => ("Anexado al portapapeles.", "Appended to clipboard."),
            Self::Unavailable => (
                "No se pudo actualizar el portapapeles.",
                "Could not update clipboard.",
            ),
        };
        language.text(spanish, english)
    }
}
