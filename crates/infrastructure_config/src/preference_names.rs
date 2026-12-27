use domain::{PreferenceKey, TextFormattingKey, VoiceKey, WebKey};

struct PreferenceNames {
    current: &'static str,
    legacy: Option<&'static str>,
}

const fn names(preference: PreferenceKey) -> PreferenceNames {
    match preference {
        PreferenceKey::PauseMaximum => PreferenceNames {
            current: "maximum-pause-ms",
            legacy: Some("pausa-maxima-ms"),
        },
        PreferenceKey::PauseFinal => PreferenceNames {
            current: "final-pause-ms",
            legacy: Some("pausa-final-ms"),
        },
        PreferenceKey::Echo => PreferenceNames {
            current: "echo",
            legacy: Some("eco"),
        },
        PreferenceKey::TextFormatting(key) => formatting_names(key),
        PreferenceKey::FormatToTheNavigate => PreferenceNames {
            current: "format-on-navigation",
            legacy: Some("formato-al-navegar"),
        },
        PreferenceKey::AdaptiveTerminalOutput => PreferenceNames {
            current: "adaptive-terminal-output",
            legacy: Some("salida-terminal-adaptativa"),
        },
        PreferenceKey::Web(key) => web_names(key),
        PreferenceKey::Capitals => PreferenceNames {
            current: "capitals",
            legacy: Some("mayusculas"),
        },
        PreferenceKey::ReaderKey => PreferenceNames {
            current: "screen-reader-key",
            legacy: Some("tecla-lector"),
        },
        PreferenceKey::Speech(key) => voice_names(key),
    }
}

// Reading a page when it loads, and the notice of the mode.
const fn web_names(key: WebKey) -> PreferenceNames {
    match key {
        WebKey::SayAllOnLoad => PreferenceNames {
            current: "say-all-on-page-load",
            legacy: Some("decir-todo-al-cargar-pagina"),
        },
        WebKey::ModeNotice => PreferenceNames {
            current: "web-mode-notice",
            legacy: None,
        },
    }
}

// The voice, its speed, the device that computes it and its output.
const fn voice_names(key: VoiceKey) -> PreferenceNames {
    match key {
        VoiceKey::Engine => PreferenceNames {
            current: "voice",
            legacy: Some("voz"),
        },
        VoiceKey::Rate => PreferenceNames {
            current: "speech-rate",
            legacy: Some("velocidad"),
        },
        VoiceKey::DanielaDevice => PreferenceNames {
            current: "daniela-device",
            legacy: None,
        },
        VoiceKey::OutputAwake => PreferenceNames {
            current: "output-awake",
            legacy: None,
        },
    }
}

// Text formatting switches keep their individual file names.
const fn formatting_names(key: TextFormattingKey) -> PreferenceNames {
    match key {
        TextFormattingKey::Indentation => PreferenceNames {
            current: "indentation",
            legacy: Some("sangria"),
        },
        TextFormattingKey::ProgrammingProfile => PreferenceNames {
            current: "programming-profile",
            legacy: None,
        },
    }
}

#[must_use]
pub const fn key_name(key: PreferenceKey) -> &'static str {
    names(key).current
}

pub(crate) const fn legacy_key_name(key: PreferenceKey) -> Option<&'static str> {
    names(key).legacy
}

#[must_use]
pub fn key_by_name(name: &str) -> Option<PreferenceKey> {
    PreferenceKey::ALL_FEMININE.into_iter().find(|key| {
        let candidate = names(*key);
        candidate.current == name || candidate.legacy == Some(name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_and_legacy_key_names_resolve_to_the_same_preference() {
        for key in PreferenceKey::ALL_FEMININE {
            assert_eq!(key_by_name(key_name(key)), Some(key));
            if let Some(legacy) = legacy_key_name(key) {
                assert_ne!(key_name(key), legacy);
                assert_eq!(key_by_name(legacy), Some(key));
            }
        }
    }
}
