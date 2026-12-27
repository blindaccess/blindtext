//! Proprietary metadata; no view depends on the memory of the C engine.
use std::num::NonZeroU8;
use std::sync::Arc;

/// Independent copy of the voices listed during preparation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogVoicesEspeak {
    pub(super) voices: Arc<Vec<SpeechEspeak>>,
}

impl CatalogVoicesEspeak {
    #[must_use]
    pub fn voices(&self) -> &[SpeechEspeak] {
        &self.voices
    }

    /// Returns each voice/language pair with identical UTF8 label, in backend order. Does not
    /// normalize, choose a voice or query C. The iterator lends the catalog and the label for its
    /// entire use; the snapshot may survive the closed engine.
    pub fn per_language<'a>(
        &'a self,
        accessible_label: &'a str,
    ) -> impl Iterator<Item = MatchLanguageEspeak<'a>> + 'a {
        self.voices.iter().flat_map(move |voice| {
            voice.languages.iter().filter_map(move |language| {
                (!accessible_label.is_empty() && language.accessible_label == accessible_label)
                    .then_some(MatchLanguageEspeak { voice, language })
            })
        })
    }
}

/// Borrowed pair of a voice and a language entry from the same snapshot.
#[derive(Debug, Clone, Copy)]
pub struct MatchLanguageEspeak<'a> {
    voice: &'a SpeechEspeak,
    language: &'a LanguageSpeechEspeak,
}

impl<'a> MatchLanguageEspeak<'a> {
    #[must_use]
    pub fn voice(&self) -> &'a SpeechEspeak {
        self.voice
    }

    #[must_use]
    pub fn language(&self) -> &'a LanguageSpeechEspeak {
        self.language
    }
}

/// Public metadata of a voice, without the internal C selection fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeechEspeak {
    pub(super) object_name: String,
    pub(super) identifier: String,
    pub(super) languages: Vec<LanguageSpeechEspeak>,
    pub(super) gender: GenderSpeechEspeak,
    pub(super) age: AgeSpeechEspeak,
}

impl SpeechEspeak {
    #[must_use]
    pub fn object_name(&self) -> &str {
        &self.object_name
    }

    /// Backend key, relative to its data; it is not a path chosen by the user.
    #[must_use]
    pub fn identifier(&self) -> &str {
        &self.identifier
    }

    #[must_use]
    pub fn languages(&self) -> &[LanguageSpeechEspeak] {
        &self.languages
    }

    #[must_use]
    pub fn gender(&self) -> GenderSpeechEspeak {
        self.gender
    }

    #[must_use]
    pub fn age(&self) -> AgeSpeechEspeak {
        self.age
    }
}

/// Original backend label; conformance to BCP 47 is not presumed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageSpeechEspeak {
    pub(super) accessible_label: String,
    pub(super) precedence: PriorityLanguageEspeak,
}

impl LanguageSpeechEspeak {
    #[must_use]
    pub fn accessible_label(&self) -> &str {
        &self.accessible_label
    }

    #[must_use]
    pub fn precedence(&self) -> PriorityLanguageEspeak {
        self.precedence
    }
}

/// Non-null eSpeak priority: a lower number expresses higher preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PriorityLanguageEspeak(pub(super) NonZeroU8);

impl PriorityLanguageEspeak {
    #[must_use]
    pub fn input_value(self) -> u8 {
        self.0.get()
    }
}

/// The gender byte is interpreted without converting C values to Rust enumerations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenderSpeechEspeak {
    NothingSelected,
    Masculine,
    Feminine,
    Unknown(u8),
}

impl From<u8> for GenderSpeechEspeak {
    fn from(input_value: u8) -> Self {
        match input_value {
            0 => Self::NothingSelected,
            1 => Self::Masculine,
            2 => Self::Feminine,
            other_item => Self::Unknown(other_item),
        }
    }
}

/// Zero means unspecified age; the other bytes express years.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgeSpeechEspeak {
    NoSpecified,
    Years(NonZeroU8),
}

impl From<u8> for AgeSpeechEspeak {
    fn from(input_value: u8) -> Self {
        NonZeroU8::new(input_value).map_or(Self::NoSpecified, Self::Years)
    }
}
