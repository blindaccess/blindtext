//! Selects the session language.
//!
//! `LC_ALL` takes precedence over `LC_MESSAGES` and `LANG`. The first recognized value wins.
//! Spanish is the default when no value identifies a supported language.

/// A session language the reader recognizes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SessionLanguage {
    /// Spanish; also the fallback when the session does not request a known language.
    #[default]
    Spanish,
    /// English uses the available localized catalogs.
    English,
}

impl SessionLanguage {
    /// The BCP 47 language subtag, to look up the voice or the catalog.
    #[must_use]
    pub const fn accessible_label(self) -> &'static str {
        match self {
            Self::Spanish => "es",
            Self::English => "en",
        }
    }

    /// Selects the text for the requested language.
    #[must_use]
    pub(crate) const fn text(self, spanish: &'static str, english: &'static str) -> &'static str {
        match self {
            Self::Spanish => spanish,
            Self::English => english,
        }
    }
}

/// The language of a `LANG` or `LC_*` value, if it is one of the recognized ones.
///
/// Accepts `es`, `es_AR.UTF-8`, `es_AR@euro`; `C`, `POSIX`, empty and unknown values do not request
/// a language.
#[must_use]
pub fn of_value(input_value: &str) -> Option<SessionLanguage> {
    let trimmed = input_value.trim();
    if trimmed.is_empty() || trimmed == "C" || trimmed == "POSIX" {
        return None;
    }
    let subtag = trimmed
        .split(['.', '@', '_', '-'])
        .next()
        .unwrap_or(trimmed);
    if subtag.eq_ignore_ascii_case("es") {
        Some(SessionLanguage::Spanish)
    } else if subtag.eq_ignore_ascii_case("en") {
        Some(SessionLanguage::English)
    } else {
        None
    }
}

/// The session language with POSIX precedence. If none is recognized, Spanish.
///
/// If `LC_ALL` requests a language the reader does not recognize, it keeps looking in `LC_MESSAGES`
/// and in `LANG` before falling back to Spanish: a language the user configured somewhere is
/// preferable to the fixed fallback.
#[must_use]
pub fn of_values(
    lc_all: Option<&str>,
    lc_messages: Option<&str>,
    lang: Option<&str>,
) -> SessionLanguage {
    [lc_all, lc_messages, lang]
        .into_iter()
        .flatten()
        .find_map(of_value)
        .unwrap_or_default()
}

#[cfg(test)]
mod test_suite {
    use super::{SessionLanguage, of_value, of_values};

    #[test]
    fn recognizes_session_subtag() {
        assert_eq!(of_value("es_AR.UTF-8"), Some(SessionLanguage::Spanish));
        assert_eq!(of_value("es_ES@euro"), Some(SessionLanguage::Spanish));
        assert_eq!(of_value("en_US.UTF-8"), Some(SessionLanguage::English));
        assert_eq!(of_value("en"), Some(SessionLanguage::English));
        assert_eq!(of_value("ES-ar"), Some(SessionLanguage::Spanish));
    }

    #[test]
    fn unspecified_language_is_not_changed() {
        for input_value in ["", "C", "POSIX", "fr_FR.UTF-8", "de_DE.UTF-8", "esperanto"] {
            assert_eq!(of_value(input_value), None, "{input_value}");
        }
    }

    #[test]
    fn locale_precedence_is_lc_all_then_lc_messages_then_lang() {
        assert_eq!(
            of_values(
                Some("en_US.UTF-8"),
                Some("es_AR.UTF-8"),
                Some("es_AR.UTF-8")
            ),
            SessionLanguage::English
        );
        assert_eq!(
            of_values(None, Some("en_GB.UTF-8"), Some("es_AR.UTF-8")),
            SessionLanguage::English
        );
        assert_eq!(
            of_values(None, None, Some("es_AR.UTF-8")),
            SessionLanguage::Spanish
        );
    }

    #[test]
    fn unknown_language_falls_back_to_spanish() {
        assert_eq!(of_values(None, None, None), SessionLanguage::Spanish);
        assert_eq!(
            of_values(Some("fr_FR.UTF-8"), Some("de_DE"), Some("it_IT")),
            SessionLanguage::Spanish
        );
        assert_eq!(
            of_values(Some("C"), Some("POSIX"), None),
            SessionLanguage::Spanish
        );
        assert_eq!(SessionLanguage::Spanish.accessible_label(), "es");
        assert_eq!(SessionLanguage::English.accessible_label(), "en");
    }
}
