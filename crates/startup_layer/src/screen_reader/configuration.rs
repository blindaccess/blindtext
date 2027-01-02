//! the reader's configuration: the one that the real reader and `diagnostico hablar-foco` share.
//!
//! the default values are those of the `speak-focus` command line. the measurement's tests (finish
//! after N focus events, put the kernel to sleep after the first phrase) are `None` in the real
//! reader and are only set by the diagnostic.

use clap::ValueEnum;
use domain::{
    EchoMode, PAUSE_FINAL_PER_OMISSION_MS, PAUSE_MAXIMUM_PER_OMISSION_MS, ReaderKey, ReaderVoice,
    VoicePath,
};

/// which threads share the kernel CPU (f11.029, decision 0056).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum CoreAffinity {
    // the comments of these are not `///`, because the help would show them: the option explains them
    // the kernel, the bus and the input on the kernel CPU.
    #[default]
    #[value(name = "core", alias = "nucleo")]
    Core,
    // the same, and also the voice worker.
    #[value(name = "with-voice", alias = "con-voz")]
    WithSpeech,
    // no thread pinned.
    #[value(name = "none", alias = "no")]
    No,
}

/// which other reader compatibility is declared with (decision d08).
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum ReaderCompatibility {
    // leaves the exact argument `orca` on the command line, which is what Chromium looks at to
    // enable its accessibility.
    Orca,
}

/// the reader's options, with the defaults of `speak-focus`.
// Each boolean represents an independent reader option.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug)]
pub struct ReaderConfig {
    pub affinity: CoreAffinity,
    pub cpu_core: Option<u32>,
    pub portion_us: u64,
    pub rotation_us: u64,
    pub window_rotation_ms: u64,
    /// `node.latency` requested from pipewire, in frames; `None` leaves the default.
    pub latency: Option<u32>,
    /// base of the requested latency, in hertz; `None` leaves the default.
    pub latency_base: Option<u32>,
    /// current audio that the voice may write ahead of the callback, in samples.
    pub lead: Option<usize>,
    pub reverberation: EchoMode,
    pub indentation: bool,
    pub programming_profile: bool,
    pub format_to_the_navigate: bool,
    pub adaptive_terminal_output: bool,
    pub say_all_on_page_load: bool,
    /// How a capital letter read alone is marked (decision 0108).
    pub capitals: domain::StyleUppercase,
    /// How a change of mode in a web page is told.
    pub web_mode: domain::WebModeNotice,
    /// which key acts as the reader's modifier; only the preferences file chooses it (decision
    /// 0064).
    pub key_reader: ReaderKey,
    pub without_prewarmed: bool,
    pub chunk_espeak_ms: u64,
    pub without_trim: bool,
    pub without_trim_final: bool,
    pub pause_final_ms: u64,
    /// cap on the clause pause between segments, in milliseconds; `None` leaves espeak's. default
    /// `domain::PAUSE_MAXIMUM_PER_OMISSION_MS`, chosen by ear by the user (decision 0059); the real
    /// reader also takes it from the preferences file (0062).
    pub pause_maximum_ms: Option<u64>,
    /// which engine speaks (f12, decision 0072): the preferences file chooses it and `--voice`
    /// overrides it.
    pub voice: ReaderVoice,
    /// Speed of every voice (decision 0129).
    pub speech_rate: domain::SpeechRate,
    /// Daniela's ONNX Runtime library; `None` uses the one in the package in the user's home.
    pub onnxruntime: Option<VoicePath>,
    /// Daniela's voice folder; `None` uses the one in the package in the user's home.
    pub voices: Option<VoicePath>,
    /// Folder of a smaller Piper voice for navigation in the mixed voice; `None` uses eSpeak.
    pub navigation_voice: Option<VoicePath>,
    /// optional path to Daniela's package.
    pub package_daniela: Option<VoicePath>,
    /// keeps Daniela's models resident when the system allows it.
    pub block_weights_daniela: bool,
    /// Daniela's inference threads; zero leaves `infrastructure_speech::THREADS_PER_OMISSION`.
    pub threads_daniela: u8,
    /// Daniela's pitch adjustment when preparing the voice.
    pub tone_daniela: domain::DanielaPitch,
    /// Daniela's ONNX synthesis speed.
    pub speed_daniela: domain::DanielaSpeed,
    /// optional threshold for using eSpeak above this Daniela speed.
    pub threshold_espeak_daniela: Option<domain::DanielaSpeed>,
    /// Device that computes Daniela.
    pub daniela_device: domain::InferenceDevice,
    /// When the silent output stays awake (decision 0127).
    pub output_awake: domain::PolicyOutputAwake,
    /// Daniela's PCM time duration.
    pub daniela_duration: domain::DanielaDuration,
    /// The speed or the duration of Daniela was asked for by itself, whatever its value.
    pub daniela_own_pace: bool,
    /// for testing: finish after this number of focus events; `None` runs until a signal.
    pub events: Option<u32>,
    /// for testing: put the kernel to sleep after the first phrase.
    pub stop_core_ms: Option<u64>,
}

#[cfg(target_os = "linux")]
impl ReaderConfig {
    /// What the loop has to know to say the texts.
    #[must_use]
    pub const fn of_texts(&self) -> reader_loop::event_loop::TextPreferences {
        reader_loop::event_loop::TextPreferences {
            echo: self.reverberation,
            indentation: self.indentation,
            programming_profile: self.programming_profile,
            capitals: self.capitals,
            web_mode: self.web_mode,
            announces_format: self.format_to_the_navigate,
            voice: self.voice,
            say_all_on_page_load: self.say_all_on_page_load,
            adaptive_terminal: self.adaptive_terminal_output,
        }
    }
}

impl Default for ReaderConfig {
    fn default() -> Self {
        Self {
            affinity: CoreAffinity::Core,
            cpu_core: None,
            portion_us: 100,
            rotation_us: 0,
            window_rotation_ms: 50,
            latency: None,
            latency_base: None,
            lead: None,
            reverberation: EchoMode::ConfirmedItem,
            indentation: false,
            programming_profile: false,
            format_to_the_navigate: false,
            adaptive_terminal_output: domain::Preferences::default().adaptive_terminal_output,
            say_all_on_page_load: false,
            capitals: domain::StyleUppercase::Nothing,
            web_mode: domain::WebModeNotice::Tone,
            key_reader: ReaderKey::Insert,
            without_prewarmed: false,
            chunk_espeak_ms: 60,
            without_trim: false,
            without_trim_final: false,
            pause_final_ms: PAUSE_FINAL_PER_OMISSION_MS,
            pause_maximum_ms: Some(PAUSE_MAXIMUM_PER_OMISSION_MS),
            voice: ReaderVoice::Espeak,
            speech_rate: domain::SpeechRate::default(),
            onnxruntime: None,
            voices: None,
            navigation_voice: None,
            package_daniela: None,
            block_weights_daniela: false,
            threads_daniela: 0,
            tone_daniela: domain::DanielaPitch::default(),
            speed_daniela: domain::DanielaSpeed::default(),
            threshold_espeak_daniela: None,
            daniela_device: domain::InferenceDevice::default(),
            output_awake: domain::PolicyOutputAwake::default(),
            daniela_duration: domain::DanielaDuration::default(),
            daniela_own_pace: false,
            events: None,
            stop_core_ms: None,
        }
    }
}

impl ReaderConfig {
    /// The effective voice chosen before loading the models.
    pub(crate) fn speech_effective(&self) -> ReaderVoice {
        if matches!(self.voice, ReaderVoice::Daniela | ReaderVoice::Mixed)
            && self
                .threshold_espeak_daniela
                .is_some_and(|threshold| self.speed_daniela.percentage() > threshold.percentage())
        {
            ReaderVoice::Espeak
        } else {
            self.voice
        }
    }
}

#[cfg(test)]
mod tests_threshold {
    use super::*;
    use domain::DanielaSpeed;

    #[test]
    fn selects_only_above_threshold() {
        for voice in [ReaderVoice::Daniela, ReaderVoice::Mixed] {
            let mut config = ReaderConfig {
                voice,
                ..ReaderConfig::default()
            };
            assert_eq!(config.speech_effective(), voice);
            config.threshold_espeak_daniela = DanielaSpeed::new(100);
            for (percentage, expected_item) in
                [(99, voice), (100, voice), (101, ReaderVoice::Espeak)]
            {
                config.speed_daniela = DanielaSpeed::new(percentage).unwrap();
                assert_eq!(config.speech_effective(), expected_item);
            }
            for speech_without_threshold in [ReaderVoice::Espeak, ReaderVoice::Rhvoice] {
                config.voice = speech_without_threshold;
                assert_eq!(config.speech_effective(), speech_without_threshold);
            }
        }
    }
}
