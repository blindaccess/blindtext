//! File values of the voice settings: the engine, its speed, its device and its output.

use domain::{PolicyOutputAwake, ReaderVoice, SpeechRate, VoiceKey, VoiceName, VoiceValue};
use toml_edit::{Item, Value};

use crate::device_names::{NAMES_DEVICE, device_by_name, device_name};
use crate::value_format::AcceptedValues;

/// The engine names, in the order of [`ReaderVoice::ALL_FEMININE`].
const NAMES_SPEECH: [&str; 4] = ["espeak", "daniela", "mixta", "rhvoice"];

/// The names of the output setting, in the order of [`PolicyOutputAwake::ALL`].
const NAMES_AWAKE: [&str; 3] = [
    awake_name(PolicyOutputAwake::ALL[0]),
    awake_name(PolicyOutputAwake::ALL[1]),
    awake_name(PolicyOutputAwake::ALL[2]),
];

/// The file name of a voice.
#[must_use]
pub fn name_speech(voice: &ReaderVoice) -> &str {
    match voice {
        ReaderVoice::Espeak => "espeak",
        ReaderVoice::Daniela => "daniela",
        ReaderVoice::Mixed => "mixta",
        ReaderVoice::Rhvoice => "rhvoice",
        ReaderVoice::Installed(name) => name.as_text(),
    }
}

/// The voice of a name: an engine, or a voice that the user added. `None` if it cannot be a name.
#[must_use]
pub fn speech_per_name(name: &str) -> Option<ReaderVoice> {
    ReaderVoice::ALL_FEMININE
        .into_iter()
        .find(|voice| name_speech(voice) == name)
        .or_else(|| VoiceName::new(name).map(ReaderVoice::Installed))
}

// The file name of a choice for the output.
const fn awake_name(policy: PolicyOutputAwake) -> &'static str {
    match policy {
        PolicyOutputAwake::Always => "always",
        PolicyOutputAwake::PluggedIn => "plugged-in",
        PolicyOutputAwake::Never => "never",
    }
}

// The choice of a name, or `None` if it does not exist.
fn awake_by_name(name: &str) -> Option<PolicyOutputAwake> {
    PolicyOutputAwake::ALL
        .into_iter()
        .find(|policy| awake_name(*policy) == name)
}

// The values that a setting accepts.
pub(crate) const fn voice_accepted(key: VoiceKey) -> AcceptedValues {
    match key {
        VoiceKey::Engine => AcceptedValues::NamesOrVoice(&NAMES_SPEECH),
        VoiceKey::Rate => AcceptedValues::ValueRange {
            minimum: SpeechRate::MINIMUM as u64,
            greatest: SpeechRate::MAXIMUM as u64,
        },
        VoiceKey::DanielaDevice => AcceptedValues::Names(&NAMES_DEVICE),
        VoiceKey::OutputAwake => AcceptedValues::Names(&NAMES_AWAKE),
    }
}

// The value typed in the terminal, or `None` if the setting does not accept it.
pub(crate) fn voice_from_text(key: VoiceKey, text: &str) -> Option<VoiceValue> {
    match key {
        VoiceKey::Engine => speech_per_name(text).map(VoiceValue::Engine),
        VoiceKey::Rate => rate(text.parse().ok()?),
        VoiceKey::DanielaDevice => device_by_name(text).map(VoiceValue::DanielaDevice),
        VoiceKey::OutputAwake => awake_by_name(text).map(VoiceValue::OutputAwake),
    }
}

// The value read from the file, where only the speed is a number.
pub(crate) fn voice_from_toml(key: VoiceKey, item: &Item) -> Option<VoiceValue> {
    match key {
        VoiceKey::Rate => rate(item.as_integer()?),
        VoiceKey::Engine | VoiceKey::DanielaDevice | VoiceKey::OutputAwake => {
            voice_from_text(key, item.as_str()?)
        }
    }
}

fn rate(words_per_minute: i64) -> Option<VoiceValue> {
    let words_per_minute = u16::try_from(words_per_minute).ok()?;
    SpeechRate::new(words_per_minute).map(VoiceValue::Rate)
}

// The value as the file writes it.
pub(crate) fn voice_to_toml(value: VoiceValue) -> Value {
    match value {
        VoiceValue::Engine(voice) => Value::from(name_speech(&voice)),
        VoiceValue::Rate(rate) => Value::from(i64::from(rate.words_per_minute())),
        VoiceValue::DanielaDevice(device) => Value::from(device_name(device)),
        VoiceValue::OutputAwake(policy) => Value::from(awake_name(policy)),
    }
}

// The value as the terminal shows it.
pub(crate) fn voice_text(value: VoiceValue) -> String {
    match value {
        VoiceValue::Engine(voice) => name_speech(&voice).to_owned(),
        VoiceValue::Rate(rate) => rate.words_per_minute().to_string(),
        VoiceValue::DanielaDevice(device) => device_name(device).to_owned(),
        VoiceValue::OutputAwake(policy) => awake_name(policy).to_owned(),
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // Every name of every setting gives back its own value.
    #[test]
    fn each_name_returns_its_value() {
        for key in [
            VoiceKey::Engine,
            VoiceKey::DanielaDevice,
            VoiceKey::OutputAwake,
        ] {
            let (AcceptedValues::Names(names) | AcceptedValues::NamesOrVoice(names)) =
                voice_accepted(key)
            else {
                panic!("the setting has names");
            };
            for name in names {
                assert_eq!(
                    voice_from_text(key, name).map(voice_text).as_deref(),
                    Some(*name)
                );
            }
            let other = voice_from_text(key, "other");
            assert_eq!(other.is_some(), key == VoiceKey::Engine);
            assert_eq!(voice_from_text(key, " other"), None);
        }
        assert_eq!(
            ReaderVoice::ALL_FEMININE.each_ref().map(name_speech),
            NAMES_SPEECH
        );
        assert_eq!(NAMES_AWAKE, ["always", "plugged-in", "never"]);
    }

    // The speed is a number inside its range, in the terminal and in the file.
    #[test]
    fn the_speed_is_a_number() {
        for (text, valid) in [("79", false), ("80", true), ("450", true), ("451", false)] {
            let value = voice_from_text(VoiceKey::Rate, text);
            assert_eq!(value.is_some(), valid);
            let number = text.parse::<i64>().ok().map(Value::from).map(Item::Value);
            let item = number.unwrap_or_default();
            assert_eq!(voice_from_toml(VoiceKey::Rate, &item), value);
        }
        for text in ["", "-80", "fast", "65616"] {
            assert_eq!(voice_from_text(VoiceKey::Rate, text), None);
        }
        let quoted = Item::Value(Value::from("375"));
        assert_eq!(voice_from_toml(VoiceKey::Rate, &quoted), None);
    }
}
