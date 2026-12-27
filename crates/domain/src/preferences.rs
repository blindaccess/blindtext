//! user preferences the reader takes at startup (f31.001, f31.010, decision 0062).
//!
//! each value is of a type that exists only valid: the file, the command line and `blindtext config
//! poner` go through the same constructors.

use thiserror::Error;

use crate::inference_device::InferenceDevice;
use crate::policy_output_awake::PolicyOutputAwake;
use crate::presentation::StyleUppercase;
use crate::speech_rate::SpeechRate;
use crate::voice_settings::{ReaderVoice, VoiceKey, VoiceValue};
use crate::web_settings::{WebKey, WebModeNotice, WebValue};

/// error when validating a preference value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ErrorPreference {
    #[error("preferencia.fuera_de_rango")]
    OutsideOfRange,
    #[error("preferencia.ruta_invalida")]
    PathInvalidates,
}

/// the absolute path to an artifact the reader needs (the ONNX library or the voice).
///
/// exists only valid: not empty, absolute, without NUL, and of reasonable length. It is not stored
/// in [`Preferencias`] because a path is not a copyable value; `arranque` reads it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct VoicePath(String);

impl VoicePath {
    /// the maximum length of a path, in bytes.
    pub const MAXIMUM: usize = 4096;

    /// validates the path.
    ///
    /// # Errors
    ///
    /// [`ErrorPreferencia::RutaInvalida`] if it is empty, does not start with `/`, carries a NUL,
    /// or exceeds [`RutaVoz::MAXIMO`].
    pub fn new_instance(input_value: &str) -> Result<Self, ErrorPreference> {
        if input_value.is_empty()
            || input_value.len() > Self::MAXIMUM
            || !input_value.starts_with('/')
            || input_value.contains('\0')
        {
            return Err(ErrorPreference::PathInvalidates);
        }
        Ok(Self(input_value.to_owned()))
    }

    /// the path as text.
    #[must_use]
    pub fn as_text(&self) -> &str {
        &self.0
    }
}

/// a pause in milliseconds within the range `MINIMO..=MAXIMO`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PauseMs<const MINIMUM: u64, const MAXIMUM: u64>(u64);

impl<const MINIMUM: u64, const MAXIMUM: u64> PauseMs<MINIMUM, MAXIMUM> {
    /// the smallest accepted value, in milliseconds.
    pub const MINIMUM_MS: u64 = MINIMUM;
    /// the largest accepted value, in milliseconds.
    pub const MAXIMUM_MS: u64 = MAXIMUM;

    /// validates the milliseconds.
    ///
    /// # Errors
    ///
    /// returns [`ErrorPreferencia::FueraDeRango`] if `ms` falls outside `MINIMO..=MAXIMO`.
    pub const fn new_instance(ms: u64) -> Result<Self, ErrorPreference> {
        if ms < MINIMUM || ms > MAXIMUM {
            return Err(ErrorPreference::OutsideOfRange);
        }
        Ok(Self(ms))
    }

    /// the validated milliseconds.
    #[must_use]
    pub const fn ms(self) -> u64 {
        self.0
    }
}

/// cap of the clause pause between segments (decision 0059): from 10 to 2000 ms.
pub type PauseMaximum = PauseMs<10, 2000>;

/// silence kept at the end of each trimmed synthesis: from 0 to 2000 ms.
pub type PauseFinal = PauseMs<0, 2000>;

/// default maximum pause between segments: the user chose it by ear on 2026-11-20 among 40, 80,
/// 120, 160 and the natural one (decision 0059).
pub const PAUSE_MAXIMUM_PER_OMISSION_MS: u64 = 60;

/// default final pause: the loop's delivery gap already separates the parts (f10.021).
pub const PAUSE_FINAL_PER_OMISSION_MS: u64 = 0;

/// echo mode in an editable field.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum EchoMode {
    /// says the character as soon as the key arrives.
    Immediate,
    /// says the character when the inserted text event arrives.
    #[default]
    ConfirmedItem,
    Word,
    Sentence,
    /// no hace eco.
    No,
}

impl EchoMode {
    pub const ALL_MASCULINE: [Self; 5] = [
        Self::Immediate,
        Self::ConfirmedItem,
        Self::Word,
        Self::Sentence,
        Self::No,
    ];
}

/// which key acts as the reader's modifier (decision 0064).
///
/// Orca separates the two in its distributions: "desktop" accepts Insert and "laptop" accepts Caps
/// Lock. Here it is a preference because capturing Caps Lock for everyone would take away from
/// whoever types in capitals their usual key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ReaderKey {
    /// Insert only: the desktop distribution.
    #[default]
    Insert,
    /// Caps Lock only: the laptop distribution.
    LockUppercase,
    /// both, with the same effect.
    BothFeminine,
}

impl ReaderKey {
    /// the three options, in the order they are listed to the user.
    pub const ALL_FEMININE: [Self; 3] = [Self::Insert, Self::LockUppercase, Self::BothFeminine];

    /// says whether the chosen key is Insert, the desktop distribution's key.
    ///
    /// With Insert, the keypad's Insert also works (`KP_Insert`, with Num Lock off), as in Orca
    /// (f08.016); with Caps Lock alone, it does not.
    #[must_use]
    pub const fn includes_insert(self) -> bool {
        matches!(self, Self::Insert | Self::BothFeminine)
    }
}

/// Independent switches for reading and formatting text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextFormattingKey {
    Indentation,
    ProgrammingProfile,
}

/// the preferences that exist today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PreferenceKey {
    /// [`PausaMaxima`].
    PauseMaximum,
    /// [`PausaFinal`].
    PauseFinal,
    /// [`ModoEco`].
    Echo,
    TextFormatting(TextFormattingKey),
    FormatToTheNavigate,
    AdaptiveTerminalOutput,
    Web(WebKey),
    /// How capital letters are marked.
    Capitals,
    /// [`TeclaLector`].
    ReaderKey,
    Speech(VoiceKey),
}

impl PreferenceKey {
    /// all keys, in the order they are shown to the user.
    pub const ALL_FEMININE: [Self; 15] = [
        Self::PauseMaximum,
        Self::Echo,
        Self::PauseFinal,
        Self::ReaderKey,
        Self::Speech(VoiceKey::Engine),
        Self::Speech(VoiceKey::Rate),
        Self::Speech(VoiceKey::DanielaDevice),
        Self::Speech(VoiceKey::OutputAwake),
        Self::TextFormatting(TextFormattingKey::Indentation),
        Self::TextFormatting(TextFormattingKey::ProgrammingProfile),
        Self::FormatToTheNavigate,
        Self::AdaptiveTerminalOutput,
        Self::Web(WebKey::SayAllOnLoad),
        Self::Web(WebKey::ModeNotice),
        Self::Capitals,
    ];
}

/// the already validated value of a preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PreferenceValue {
    PauseMaximum(PauseMaximum),
    PauseFinal(PauseFinal),
    Echo(EchoMode),
    TextFormatting(TextFormattingKey, bool),
    FormatToTheNavigate(bool),
    AdaptiveTerminalOutput(bool),
    Web(WebValue),
    Capitals(StyleUppercase),
    ReaderKey(ReaderKey),
    Speech(VoiceValue),
}

impl PreferenceValue {
    /// the key the value belongs to.
    #[must_use]
    pub const fn keycode(self) -> PreferenceKey {
        match self {
            Self::PauseMaximum(_) => PreferenceKey::PauseMaximum,
            Self::PauseFinal(_) => PreferenceKey::PauseFinal,
            Self::Echo(_) => PreferenceKey::Echo,
            Self::TextFormatting(key, _) => PreferenceKey::TextFormatting(key),
            Self::FormatToTheNavigate(_) => PreferenceKey::FormatToTheNavigate,
            Self::AdaptiveTerminalOutput(_) => PreferenceKey::AdaptiveTerminalOutput,
            Self::Web(value) => PreferenceKey::Web(value.key()),
            Self::Capitals(_) => PreferenceKey::Capitals,
            Self::ReaderKey(_) => PreferenceKey::ReaderKey,
            Self::Speech(value) => PreferenceKey::Speech(value.key()),
        }
    }
}

/// the complete reader preferences, always valid.
#[allow(
    clippy::struct_excessive_bools,
    reason = "Preferences store independent switches"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Preferences {
    pub pause_maximum: PauseMaximum,
    pub pause_final: PauseFinal,
    pub reverberation: EchoMode,
    pub indentation: bool,
    pub programming_profile: bool,
    pub format_to_the_navigate: bool,
    pub adaptive_terminal_output: bool,
    pub say_all_on_page_load: bool,
    pub capitals: StyleUppercase,
    pub web_mode: WebModeNotice,
    pub key_reader: ReaderKey,
    pub voice: ReaderVoice,
    pub speech_rate: SpeechRate,
    pub daniela_device: InferenceDevice,
    pub output_awake: PolicyOutputAwake,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            pause_maximum: PauseMs(PAUSE_MAXIMUM_PER_OMISSION_MS),
            pause_final: PauseMs(PAUSE_FINAL_PER_OMISSION_MS),
            reverberation: EchoMode::ConfirmedItem,
            indentation: false,
            programming_profile: false,
            format_to_the_navigate: false,
            adaptive_terminal_output: true,
            say_all_on_page_load: false,
            capitals: StyleUppercase::Nothing,
            web_mode: WebModeNotice::Tone,
            key_reader: ReaderKey::Insert,
            voice: ReaderVoice::Espeak,
            speech_rate: SpeechRate::default(),
            daniela_device: InferenceDevice::Processor,
            output_awake: PolicyOutputAwake::Always,
        }
    }
}

impl Preferences {
    // Update the chosen text formatting switch.
    const fn set_text_formatting(&mut self, key: TextFormattingKey, activate: bool) {
        match key {
            TextFormattingKey::Indentation => self.indentation = activate,
            TextFormattingKey::ProgrammingProfile => self.programming_profile = activate,
        }
    }

    // Read the chosen text formatting switch.
    const fn text_formatting_enabled(&self, key: TextFormattingKey) -> bool {
        match key {
            TextFormattingKey::Indentation => self.indentation,
            TextFormattingKey::ProgrammingProfile => self.programming_profile,
        }
    }

    // Update the chosen web setting.
    const fn set_web(&mut self, value: WebValue) {
        match value {
            WebValue::SayAllOnLoad(activate) => self.say_all_on_page_load = activate,
            WebValue::ModeNotice(notice) => self.web_mode = notice,
        }
    }

    // Read the chosen web setting.
    const fn web_value(&self, key: WebKey) -> WebValue {
        match key {
            WebKey::SayAllOnLoad => WebValue::SayAllOnLoad(self.say_all_on_page_load),
            WebKey::ModeNotice => WebValue::ModeNotice(self.web_mode),
        }
    }

    // Update the chosen voice setting.
    const fn set_voice(&mut self, value: VoiceValue) {
        match value {
            VoiceValue::Engine(voice) => self.voice = voice,
            VoiceValue::Rate(rate) => self.speech_rate = rate,
            VoiceValue::DanielaDevice(device) => self.daniela_device = device,
            VoiceValue::OutputAwake(policy) => self.output_awake = policy,
        }
    }

    // Read the chosen voice setting.
    const fn voice_value(&self, key: VoiceKey) -> VoiceValue {
        match key {
            VoiceKey::Engine => VoiceValue::Engine(self.voice),
            VoiceKey::Rate => VoiceValue::Rate(self.speech_rate),
            VoiceKey::DanielaDevice => VoiceValue::DanielaDevice(self.daniela_device),
            VoiceKey::OutputAwake => VoiceValue::OutputAwake(self.output_awake),
        }
    }

    /// replaces the value of its key.
    pub const fn put(&mut self, input_value: PreferenceValue) {
        match input_value {
            PreferenceValue::PauseMaximum(pause) => self.pause_maximum = pause,
            PreferenceValue::PauseFinal(pause) => self.pause_final = pause,
            PreferenceValue::Echo(operation_mode) => self.reverberation = operation_mode,
            PreferenceValue::TextFormatting(key, activate) => {
                self.set_text_formatting(key, activate);
            }
            PreferenceValue::FormatToTheNavigate(activate) => {
                self.format_to_the_navigate = activate;
            }
            PreferenceValue::AdaptiveTerminalOutput(activate) => {
                self.adaptive_terminal_output = activate;
            }
            PreferenceValue::Web(value) => self.set_web(value),
            PreferenceValue::Capitals(style) => self.capitals = style,
            PreferenceValue::ReaderKey(key_button) => self.key_reader = key_button,
            PreferenceValue::Speech(value) => self.set_voice(value),
        }
    }

    /// the current value of a key.
    #[must_use]
    pub const fn input_value(&self, keycode: PreferenceKey) -> PreferenceValue {
        match keycode {
            PreferenceKey::PauseMaximum => PreferenceValue::PauseMaximum(self.pause_maximum),
            PreferenceKey::PauseFinal => PreferenceValue::PauseFinal(self.pause_final),
            PreferenceKey::Echo => PreferenceValue::Echo(self.reverberation),
            PreferenceKey::TextFormatting(key) => {
                PreferenceValue::TextFormatting(key, self.text_formatting_enabled(key))
            }
            PreferenceKey::FormatToTheNavigate => {
                PreferenceValue::FormatToTheNavigate(self.format_to_the_navigate)
            }
            PreferenceKey::AdaptiveTerminalOutput => {
                PreferenceValue::AdaptiveTerminalOutput(self.adaptive_terminal_output)
            }
            PreferenceKey::Web(key) => PreferenceValue::Web(self.web_value(key)),
            PreferenceKey::Capitals => PreferenceValue::Capitals(self.capitals),
            PreferenceKey::ReaderKey => PreferenceValue::ReaderKey(self.key_reader),
            PreferenceKey::Speech(key) => PreferenceValue::Speech(self.voice_value(key)),
        }
    }
}

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn maximum_pause_accepts_boundary_values_and_rejects_outside() {
        assert_eq!(PauseMaximum::new_instance(10).unwrap().ms(), 10);
        assert_eq!(PauseMaximum::new_instance(2000).unwrap().ms(), 2000);
        assert_eq!(
            PauseMaximum::new_instance(9),
            Err(ErrorPreference::OutsideOfRange)
        );
        assert_eq!(
            PauseMaximum::new_instance(2001),
            Err(ErrorPreference::OutsideOfRange)
        );
    }

    #[test]
    fn final_pause_allows_zero() {
        assert_eq!(PauseFinal::new_instance(0).unwrap().ms(), 0);
        assert_eq!(
            PauseFinal::new_instance(2001),
            Err(ErrorPreference::OutsideOfRange)
        );
    }

    #[test]
    fn default_values_are_the_selected_values() {
        let preferences = Preferences::default();
        assert_eq!(preferences.pause_maximum.ms(), 60);
        assert_eq!(preferences.pause_final.ms(), 0);
        assert_eq!(preferences.reverberation, EchoMode::ConfirmedItem);
        assert!(!preferences.say_all_on_page_load);
        assert!(!preferences.programming_profile);
        assert_eq!(preferences.key_reader, ReaderKey::Insert);
        assert_eq!(preferences.voice, ReaderVoice::Espeak);
    }

    #[test]
    fn defaults_are_within_their_valid_range() {
        assert!(PauseMaximum::new_instance(PAUSE_MAXIMUM_PER_OMISSION_MS).is_ok());
        assert!(PauseFinal::new_instance(PAUSE_FINAL_PER_OMISSION_MS).is_ok());
    }

    #[test]
    fn set_changes_only_its_key() {
        let mut preferences = Preferences::default();
        let input_value = PreferenceValue::PauseMaximum(PauseMaximum::new_instance(80).unwrap());
        preferences.put(input_value);
        assert_eq!(
            preferences.input_value(PreferenceKey::PauseMaximum),
            input_value
        );
        assert_eq!(input_value.keycode(), PreferenceKey::PauseMaximum);
        assert_eq!(preferences.reverberation, EchoMode::ConfirmedItem);
        assert_eq!(preferences.pause_final.ms(), 0);
    }

    #[test]
    fn reader_key_can_be_set_and_read() {
        let mut preferences = Preferences::default();
        let input_value = PreferenceValue::ReaderKey(ReaderKey::LockUppercase);
        preferences.put(input_value);
        assert_eq!(
            preferences.input_value(PreferenceKey::ReaderKey),
            input_value
        );
        assert_eq!(input_value.keycode(), PreferenceKey::ReaderKey);
        assert_eq!(preferences.reverberation, EchoMode::ConfirmedItem);
    }

    #[test]
    fn only_keys_with_insert_accept_keypad_insert() {
        assert!(ReaderKey::Insert.includes_insert());
        assert!(ReaderKey::BothFeminine.includes_insert());
        assert!(!ReaderKey::LockUppercase.includes_insert());
    }

    #[test]
    fn each_key_appears_once() {
        for keycode in PreferenceKey::ALL_FEMININE {
            let times = PreferenceKey::ALL_FEMININE
                .iter()
                .filter(|another_item| **another_item == keycode)
                .count();
            assert_eq!(times, 1);
        }
        assert_eq!(PreferenceKey::ALL_FEMININE.len(), 15);
    }

    // Capital letters start unmarked and keep the chosen style.
    #[test]
    fn sets_and_reads_capitals() {
        let mut preferences = Preferences::default();
        assert_eq!(preferences.capitals, StyleUppercase::Nothing);
        preferences.put(PreferenceValue::Capitals(StyleUppercase::Tone));
        assert_eq!(
            preferences.input_value(PreferenceKey::Capitals),
            PreferenceValue::Capitals(StyleUppercase::Tone)
        );
    }

    #[test]
    fn sets_and_reads_voice() {
        let mut preferences = Preferences::default();
        let input_value = PreferenceValue::Speech(VoiceValue::Engine(ReaderVoice::Daniela));
        preferences.put(input_value);
        assert_eq!(
            preferences.input_value(PreferenceKey::Speech(VoiceKey::Engine)),
            input_value
        );
        assert_eq!(
            input_value.keycode(),
            PreferenceKey::Speech(VoiceKey::Engine)
        );
        assert_eq!(preferences.reverberation, EchoMode::ConfirmedItem);
    }

    #[test]
    fn speech_path_exists_only_when_validated() {
        assert_eq!(
            VoicePath::new_instance("/opt/voz").map(|file_path| file_path.as_text().to_owned()),
            Ok("/opt/voz".to_owned())
        );
        for invalidates in ["", "opt/voz", "./voz", "/opt/voz\0"] {
            assert_eq!(
                VoicePath::new_instance(invalidates),
                Err(ErrorPreference::PathInvalidates),
                "{invalidates:?}"
            );
        }
        assert_eq!(
            VoicePath::new_instance(&format!("/{}", "a".repeat(VoicePath::MAXIMUM))),
            Err(ErrorPreference::PathInvalidates)
        );
    }
}
