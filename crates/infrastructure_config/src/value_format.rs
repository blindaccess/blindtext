//! The names of the keys and of their values, common to the file and to `blindtext config`.
//!
//! They are stable identifiers of the file, not translatable texts: that is why they live here and
//! not in `mensajes`. The command line uses them through this module so as not to repeat them.

use crate::voice_format::{
    voice_accepted, voice_from_text, voice_from_toml, voice_text, voice_to_toml,
};
use crate::web_format::{web_accepted, web_by_name, web_name};
use domain::{
    EchoMode, PauseFinal, PauseMaximum, PreferenceKey, PreferenceValue, ReaderKey, StyleUppercase,
};
use toml_edit::{Item, TomlError, Value};

/// Which values a key accepts, to tell the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcceptedValues {
    /// A whole number between both limits, included.
    ValueRange { minimum: u64, greatest: u64 },
    /// One of these names.
    Names(&'static [&'static str]),
    /// One of these names, or the one of a voice that the user added.
    NamesOrVoice(&'static [&'static str]),
}

/// The given value does not work for the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("configuracion.valor_invalido")]
pub struct ValueInvalid(pub PreferenceKey);

/// The names of the echo modes, in the order of [`ModoEco::TODOS`].
const NAMES_ECHO: [&str; EchoMode::ALL_MASCULINE.len()] = [
    name_echo(EchoMode::ALL_MASCULINE[0]),
    name_echo(EchoMode::ALL_MASCULINE[1]),
    name_echo(EchoMode::ALL_MASCULINE[2]),
    name_echo(EchoMode::ALL_MASCULINE[3]),
    name_echo(EchoMode::ALL_MASCULINE[4]),
];
pub(crate) const NAMES_ACTIVATION: [&str; 2] = [name_activation(true), name_activation(false)];

/// The names of the reader keys, in the order of [`TeclaLector::TODAS`].
const NAMES_KEY_READER: [&str; 3] = [
    name_key_reader(ReaderKey::ALL_FEMININE[0]),
    name_key_reader(ReaderKey::ALL_FEMININE[1]),
    name_key_reader(ReaderKey::ALL_FEMININE[2]),
];

/// The names of the capital letter styles, in the order of [`StyleUppercase::ALL`].
const NAMES_CAPITALS: [&str; 3] = [
    name_capitals(StyleUppercase::ALL[0]),
    name_capitals(StyleUppercase::ALL[1]),
    name_capitals(StyleUppercase::ALL[2]),
];

/// The name of an echo mode.
#[must_use]
pub const fn name_echo(operation_mode: EchoMode) -> &'static str {
    match operation_mode {
        EchoMode::Immediate => "inmediato",
        EchoMode::ConfirmedItem => "confirmado",
        EchoMode::Word => "palabra",
        EchoMode::Sentence => "oracion",
        EchoMode::No => "no",
    }
}

/// The echo mode for a name, or `None` if it does not exist.
#[must_use]
pub fn echo_per_name(object_name: &str) -> Option<EchoMode> {
    EchoMode::ALL_MASCULINE
        .into_iter()
        .find(|operation_mode| name_echo(*operation_mode) == object_name)
}

pub(crate) const fn name_activation(activate: bool) -> &'static str {
    if activate { "si" } else { "no" }
}

fn activation_per_name(
    keycode: PreferenceKey,
    object_name: &str,
) -> Result<PreferenceValue, ValueInvalid> {
    let activate = [true, false]
        .into_iter()
        .find(|activate| name_activation(*activate) == object_name)
        .ok_or(ValueInvalid(keycode))?;
    match keycode {
        PreferenceKey::TextFormatting(key) => Ok(PreferenceValue::TextFormatting(key, activate)),
        PreferenceKey::FormatToTheNavigate => Ok(PreferenceValue::FormatToTheNavigate(activate)),
        PreferenceKey::AdaptiveTerminalOutput => {
            Ok(PreferenceValue::AdaptiveTerminalOutput(activate))
        }
        _ => Err(ValueInvalid(keycode)),
    }
}

/// The name of a reader key.
#[must_use]
pub const fn name_key_reader(key_button: ReaderKey) -> &'static str {
    match key_button {
        ReaderKey::Insert => "insert",
        ReaderKey::LockUppercase => "bloqueo-mayusculas",
        ReaderKey::BothFeminine => "ambas",
    }
}

/// The reader key for a name, or `None` if it does not exist.
#[must_use]
pub fn key_reader_per_name(object_name: &str) -> Option<ReaderKey> {
    ReaderKey::ALL_FEMININE
        .into_iter()
        .find(|key_button| name_key_reader(*key_button) == object_name)
}

/// The file name of a capital letter style.
#[must_use]
pub const fn name_capitals(style: StyleUppercase) -> &'static str {
    match style {
        StyleUppercase::Nothing => "nada",
        StyleUppercase::Tone => "tono",
        StyleUppercase::Word => "palabra",
    }
}

/// The capital letter style of a name, or `None` if it does not exist.
#[must_use]
pub fn capitals_per_name(object_name: &str) -> Option<StyleUppercase> {
    StyleUppercase::ALL
        .into_iter()
        .find(|style| name_capitals(*style) == object_name)
}

/// The values a key accepts.
#[must_use]
pub const fn admitted_items(keycode: PreferenceKey) -> AcceptedValues {
    match keycode {
        PreferenceKey::PauseMaximum => AcceptedValues::ValueRange {
            minimum: PauseMaximum::MINIMUM_MS,
            greatest: PauseMaximum::MAXIMUM_MS,
        },
        PreferenceKey::PauseFinal => AcceptedValues::ValueRange {
            minimum: PauseFinal::MINIMUM_MS,
            greatest: PauseFinal::MAXIMUM_MS,
        },
        PreferenceKey::Echo => AcceptedValues::Names(&NAMES_ECHO),
        PreferenceKey::TextFormatting(_)
        | PreferenceKey::FormatToTheNavigate
        | PreferenceKey::AdaptiveTerminalOutput => AcceptedValues::Names(&NAMES_ACTIVATION),
        PreferenceKey::Capitals => AcceptedValues::Names(&NAMES_CAPITALS),
        PreferenceKey::Web(key) => web_accepted(key),
        PreferenceKey::ReaderKey => AcceptedValues::Names(&NAMES_KEY_READER),
        PreferenceKey::Speech(key) => voice_accepted(key),
    }
}

/// Builds a key's value from milliseconds.
fn value_from_ms(keycode: PreferenceKey, ms: u64) -> Result<PreferenceValue, ValueInvalid> {
    let invalid_value = ValueInvalid(keycode);
    match keycode {
        PreferenceKey::PauseMaximum => PauseMaximum::new_instance(ms)
            .map(PreferenceValue::PauseMaximum)
            .map_err(|_| invalid_value),
        PreferenceKey::PauseFinal => PauseFinal::new_instance(ms)
            .map(PreferenceValue::PauseFinal)
            .map_err(|_| invalid_value),
        PreferenceKey::Echo
        | PreferenceKey::TextFormatting(_)
        | PreferenceKey::FormatToTheNavigate
        | PreferenceKey::AdaptiveTerminalOutput
        | PreferenceKey::Capitals
        | PreferenceKey::Web(_)
        | PreferenceKey::ReaderKey
        | PreferenceKey::Speech(_) => Err(invalid_value),
    }
}

/// Interprets the value the user typed in the terminal (`blindtext config poner`).
///
/// # Errors
///
/// [`ValorInvalido`] if the text is not a value the key accepts.
pub fn value_from_text(
    keycode: PreferenceKey,
    spoken_text: &str,
) -> Result<PreferenceValue, ValueInvalid> {
    let spoken_text = spoken_text.trim();
    match keycode {
        PreferenceKey::Echo => echo_per_name(spoken_text)
            .map(PreferenceValue::Echo)
            .ok_or(ValueInvalid(keycode)),
        PreferenceKey::TextFormatting(_)
        | PreferenceKey::FormatToTheNavigate
        | PreferenceKey::AdaptiveTerminalOutput => activation_per_name(keycode, spoken_text),
        PreferenceKey::Capitals => capitals_per_name(spoken_text)
            .map(PreferenceValue::Capitals)
            .ok_or(ValueInvalid(keycode)),
        PreferenceKey::Web(key) => web_by_name(key, spoken_text)
            .map(PreferenceValue::Web)
            .ok_or(ValueInvalid(keycode)),
        PreferenceKey::ReaderKey => key_reader_per_name(spoken_text)
            .map(PreferenceValue::ReaderKey)
            .ok_or(ValueInvalid(keycode)),
        PreferenceKey::Speech(key) => voice_from_text(key, spoken_text)
            .map(PreferenceValue::Speech)
            .ok_or(ValueInvalid(keycode)),
        PreferenceKey::PauseMaximum | PreferenceKey::PauseFinal => {
            let ms = spoken_text
                .parse::<u64>()
                .map_err(|_| ValueInvalid(keycode))?;
            value_from_ms(keycode, ms)
        }
    }
}

/// Interprets a key's value read from the file.
pub(crate) fn value_from_toml(
    keycode: PreferenceKey,
    item: &Item,
) -> Result<PreferenceValue, ValueInvalid> {
    match keycode {
        PreferenceKey::Echo => item
            .as_str()
            .and_then(echo_per_name)
            .map(PreferenceValue::Echo)
            .ok_or(ValueInvalid(keycode)),
        PreferenceKey::TextFormatting(_)
        | PreferenceKey::FormatToTheNavigate
        | PreferenceKey::AdaptiveTerminalOutput => {
            activation_per_name(keycode, item.as_str().ok_or(ValueInvalid(keycode))?)
        }
        PreferenceKey::Capitals => item
            .as_str()
            .and_then(capitals_per_name)
            .map(PreferenceValue::Capitals)
            .ok_or(ValueInvalid(keycode)),
        PreferenceKey::Web(key) => item
            .as_str()
            .and_then(|name| web_by_name(key, name))
            .map(PreferenceValue::Web)
            .ok_or(ValueInvalid(keycode)),
        PreferenceKey::ReaderKey => item
            .as_str()
            .and_then(key_reader_per_name)
            .map(PreferenceValue::ReaderKey)
            .ok_or(ValueInvalid(keycode)),
        PreferenceKey::Speech(key) => voice_from_toml(key, item)
            .map(PreferenceValue::Speech)
            .ok_or(ValueInvalid(keycode)),
        PreferenceKey::PauseMaximum | PreferenceKey::PauseFinal => {
            let integer = item.as_integer().ok_or(ValueInvalid(keycode))?;
            let ms = u64::try_from(integer).map_err(|_| ValueInvalid(keycode))?;
            value_from_ms(keycode, ms)
        }
    }
}

/// The value as the file writes it.
pub(crate) fn value_to_toml(input_value: PreferenceValue) -> Value {
    match input_value {
        PreferenceValue::PauseMaximum(pause) => integer_toml(pause.ms()),
        PreferenceValue::PauseFinal(pause) => integer_toml(pause.ms()),
        PreferenceValue::Echo(operation_mode) => Value::from(name_echo(operation_mode)),
        PreferenceValue::TextFormatting(_, activate)
        | PreferenceValue::FormatToTheNavigate(activate)
        | PreferenceValue::AdaptiveTerminalOutput(activate) => {
            Value::from(name_activation(activate))
        }
        PreferenceValue::Capitals(style) => Value::from(name_capitals(style)),
        PreferenceValue::Web(value) => Value::from(web_name(value)),
        PreferenceValue::ReaderKey(key_button) => Value::from(name_key_reader(key_button)),
        PreferenceValue::Speech(value) => voice_to_toml(value),
    }
}

/// An integer from the file; validated pauses do not exceed 2000, so it always fits in `i64`.
fn integer_toml(ms: u64) -> Value {
    Value::from(i64::try_from(ms).unwrap_or(i64::MAX))
}

/// The value as written in the terminal and in the file, without quotes.
#[must_use]
pub fn text_value(input_value: PreferenceValue) -> String {
    match input_value {
        PreferenceValue::PauseMaximum(pause) => pause.ms().to_string(),
        PreferenceValue::PauseFinal(pause) => pause.ms().to_string(),
        PreferenceValue::Echo(operation_mode) => name_echo(operation_mode).to_owned(),
        PreferenceValue::TextFormatting(_, activate)
        | PreferenceValue::FormatToTheNavigate(activate)
        | PreferenceValue::AdaptiveTerminalOutput(activate) => name_activation(activate).to_owned(),
        PreferenceValue::Capitals(style) => name_capitals(style).to_owned(),
        PreferenceValue::Web(value) => web_name(value).to_owned(),
        PreferenceValue::ReaderKey(key_button) => name_key_reader(key_button).to_owned(),
        PreferenceValue::Speech(value) => voice_text(value),
    }
}

/// The line, counted from one, where the syntax error is.
pub(crate) fn line_of_error(spoken_text: &str, error: &TomlError) -> Option<usize> {
    let startup_state = error.span()?.start;
    let before = spoken_text.get(..startup_state)?;
    Some(before.matches('\n').count() + 1)
}

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]

    use crate::preference_names::{key_by_name, key_name};
    use domain::{TextFormattingKey, VoiceKey, VoiceValue};

    use super::*;

    #[test]
    fn each_key_is_restored_by_name() {
        for keycode in PreferenceKey::ALL_FEMININE {
            assert_eq!(key_by_name(key_name(keycode)), Some(keycode));
        }
        assert_eq!(key_by_name("pausa-maxima"), None);
    }

    // Round-trip both switch values and reject other names.
    #[test]
    fn programming_profile_round_trips() {
        let key = PreferenceKey::TextFormatting(TextFormattingKey::ProgrammingProfile);
        for activate in [true, false] {
            let value =
                PreferenceValue::TextFormatting(TextFormattingKey::ProgrammingProfile, activate);
            assert_eq!(value_from_text(key, &text_value(value)), Ok(value));
            assert_eq!(
                value_from_toml(key, &Item::Value(value_to_toml(value))),
                Ok(value)
            );
        }
        assert_eq!(value_from_text(key, "invalid"), Err(ValueInvalid(key)));
    }

    #[test]
    fn each_echo_mode_round_trips_by_name() {
        for operation_mode in EchoMode::ALL_MASCULINE {
            assert_eq!(
                echo_per_name(name_echo(operation_mode)),
                Some(operation_mode)
            );
        }
        assert_eq!(
            NAMES_ECHO,
            ["inmediato", "confirmado", "palabra", "oracion", "no"]
        );
    }

    #[test]
    fn reader_key_round_trips_from_its_name() {
        for key_button in ReaderKey::ALL_FEMININE {
            assert_eq!(
                key_reader_per_name(name_key_reader(key_button)),
                Some(key_button)
            );
        }
        assert_eq!(NAMES_KEY_READER, ["insert", "bloqueo-mayusculas", "ambas"]);
        let keycode = PreferenceKey::ReaderKey;
        assert_eq!(
            value_from_text(keycode, "bloqueo-mayusculas"),
            Ok(PreferenceValue::ReaderKey(ReaderKey::LockUppercase))
        );
        assert_eq!(value_from_text(keycode, "caps"), Err(ValueInvalid(keycode)));
        assert_eq!(key_by_name("tecla-lector"), Some(keycode));
    }

    // The file and the terminal read back each setting of the voice.
    #[test]
    fn voice_settings_round_trip() {
        for value in [
            VoiceValue::Engine(domain::ReaderVoice::Mixed),
            VoiceValue::Engine(crate::speech_per_name("sharvard F").unwrap()),
            VoiceValue::Rate(domain::SpeechRate::default()),
            VoiceValue::DanielaDevice(domain::InferenceDevice::OpenVinoGraphics),
            VoiceValue::OutputAwake(domain::PolicyOutputAwake::PluggedIn),
        ] {
            let value = PreferenceValue::Speech(value);
            let keycode = value.keycode();
            assert_eq!(value_from_text(keycode, &text_value(value)), Ok(value));
            assert_eq!(
                value_from_toml(keycode, &Item::Value(value_to_toml(value))),
                Ok(value)
            );
            assert_eq!(value_from_text(keycode, ""), Err(ValueInvalid(keycode)));
        }
        assert_eq!(
            key_by_name("voz"),
            Some(PreferenceKey::Speech(VoiceKey::Engine))
        );
    }

    #[test]
    fn terminal_text_is_validated_against_range() {
        let keycode = PreferenceKey::PauseMaximum;
        let input_value = value_from_text(keycode, " 80 ").unwrap();
        assert_eq!(text_value(input_value), "80");
        assert_eq!(value_from_text(keycode, "9"), Err(ValueInvalid(keycode)));
        assert_eq!(value_from_text(keycode, "2001"), Err(ValueInvalid(keycode)));
        assert_eq!(value_from_text(keycode, "-5"), Err(ValueInvalid(keycode)));
        assert_eq!(
            value_from_text(keycode, "rapido"),
            Err(ValueInvalid(keycode))
        );
    }

    #[test]
    fn echo_mode_accepts_only_its_known_names() {
        let keycode = PreferenceKey::Echo;
        assert_eq!(
            value_from_text(keycode, "inmediato"),
            Ok(PreferenceValue::Echo(EchoMode::Immediate))
        );
        assert_eq!(value_from_text(keycode, "60"), Err(ValueInvalid(keycode)));
    }

    #[test]
    fn accepted_items_are_derived_from_domain() {
        assert_eq!(
            admitted_items(PreferenceKey::PauseMaximum),
            AcceptedValues::ValueRange {
                minimum: 10,
                greatest: 2000
            }
        );
        assert_eq!(
            admitted_items(PreferenceKey::PauseFinal),
            AcceptedValues::ValueRange {
                minimum: 0,
                greatest: 2000
            }
        );
    }
}
