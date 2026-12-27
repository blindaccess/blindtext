//! Answers of a key that has nothing to read, so that it is never silent.

use crate::language::SessionLanguage;

/// The reason why a key of the reader has nothing to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandNotice {
    /// The object that had the focus is gone, and nothing has taken its place.
    NoFocus,
    /// The application does not say what has the focus.
    UnknownFocus,
    /// The focus is not inside a web page.
    NoPage,
    /// No reading has been cut a moment ago.
    NoReading,
    /// The text ends at the cursor.
    NoMoreText,
    /// The system did not give the answer.
    Unavailable,
}

impl CommandNotice {
    /// Say the reason in the language of the session.
    #[must_use]
    pub const fn text(self, language: SessionLanguage) -> &'static str {
        let (spanish, english) = match self {
            Self::NoFocus => ("Sin foco.", "No focus."),
            Self::UnknownFocus => ("No se puede leer el foco.", "The focus cannot be read."),
            Self::NoPage => ("No es una página web.", "Not a web page."),
            Self::NoReading => (
                "No hay una lectura para continuar.",
                "There is no reading to continue.",
            ),
            Self::NoMoreText => ("No hay más texto.", "No more text."),
            Self::Unavailable => ("No disponible.", "Not available."),
        };
        language.text(spanish, english)
    }
}
