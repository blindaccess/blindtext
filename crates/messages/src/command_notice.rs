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
    /// The application stopped giving the text that was being read.
    BrokenReading,
    /// The voice could not say a part of what is being read, and the reading goes on.
    UnsaidPart,
    /// The word or the sentence that was just typed did not come.
    UnreadEcho,
    /// The system did not give the answer.
    Unavailable,
    /// What was going to be read is not there any more.
    Gone,
    /// Another application has to wake up before this one can sleep.
    TooManyAsleep,
}

impl CommandNotice {
    /// Say the reason in the language of the session.
    // The notices about a text that is read or typed.
    const fn of_reading(self) -> (&'static str, &'static str) {
        match self {
            Self::NoReading => (
                "No hay una lectura para continuar.",
                "There is no reading to continue.",
            ),
            Self::NoMoreText => ("No hay más texto.", "No more text."),
            Self::BrokenReading => (
                "La lectura se cortó. La aplicación no da más texto.",
                "The reading was cut. The application gives no more text.",
            ),
            Self::UnsaidPart => (
                "La voz no pudo decir una parte.",
                "The voice could not say a part.",
            ),
            _ => (
                "No se pudo leer lo escrito.",
                "What was typed could not be read.",
            ),
        }
    }

    #[must_use]
    pub const fn text(self, language: SessionLanguage) -> &'static str {
        let (spanish, english) = match self {
            Self::NoReading
            | Self::NoMoreText
            | Self::BrokenReading
            | Self::UnsaidPart
            | Self::UnreadEcho => self.of_reading(),
            Self::NoFocus => ("Sin foco.", "No focus."),
            Self::UnknownFocus => ("No se puede leer el foco.", "The focus cannot be read."),
            Self::NoPage => ("No es una página web.", "Not a web page."),
            Self::Unavailable => ("No disponible.", "Not available."),
            Self::Gone => ("El destino ya no está.", "The destination is gone."),
            Self::TooManyAsleep => (
                "Hay demasiadas aplicaciones dormidas. Despertá otra primero.",
                "Too many applications are asleep. Wake another one first.",
            ),
        };
        language.text(spanish, english)
    }
}
