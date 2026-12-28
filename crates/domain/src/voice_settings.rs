//! The engine of the voice, its speed, the device that computes it and the output that carries it.

use crate::inference_device::InferenceDevice;
use crate::policy_output_awake::PolicyOutputAwake;
use crate::speech_rate::SpeechRate;
use crate::voice_name::VoiceName;

/// The engine that speaks (decision 0072). Without its files, the reader returns to eSpeak.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ReaderVoice {
    /// eSpeak with the es-419 voice of the system.
    #[default]
    Espeak,
    /// Daniela High, a neural voice of Piper.
    Daniela,
    /// eSpeak for navigation and Daniela for long texts.
    Mixed,
    /// `RHVoice`, with Mateo if he is there.
    Rhvoice,
    /// A voice that the user added, by its name.
    Installed(VoiceName),
}

impl ReaderVoice {
    /// Every engine that has its own name, in the order shown to the user.
    pub const ALL_FEMININE: [Self; 4] = [Self::Espeak, Self::Daniela, Self::Mixed, Self::Rhvoice];
}

/// Settings of the voice and of the output that carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VoiceKey {
    /// [`ReaderVoice`].
    Engine,
    /// [`SpeechRate`].
    Rate,
    /// [`InferenceDevice`].
    DanielaDevice,
    /// [`PolicyOutputAwake`].
    OutputAwake,
}

/// A valid value of a voice setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VoiceValue {
    Engine(ReaderVoice),
    Rate(SpeechRate),
    DanielaDevice(InferenceDevice),
    OutputAwake(PolicyOutputAwake),
}

impl VoiceValue {
    // The setting that the value belongs to.
    pub(crate) const fn key(self) -> VoiceKey {
        match self {
            Self::Engine(_) => VoiceKey::Engine,
            Self::Rate(_) => VoiceKey::Rate,
            Self::DanielaDevice(_) => VoiceKey::DanielaDevice,
            Self::OutputAwake(_) => VoiceKey::OutputAwake,
        }
    }
}
