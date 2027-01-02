//! onnx, piper, kokoro, espeak, ssip and spiel.

#![forbid(unsafe_code)]
// a reader whose errors nobody can write goes on talking
#![deny(clippy::print_stderr)]

#[cfg(target_os = "linux")]
mod engine_mixed;
#[cfg(target_os = "linux")]
pub mod engine_reader;
#[cfg(target_os = "linux")]
mod espeak;
#[cfg(target_os = "linux")]
mod phonemes;

#[cfg(target_os = "linux")]
pub mod piper_engine;
#[cfg(target_os = "linux")]
mod rhvoice;
#[cfg(any(target_os = "linux", test))]
mod text_controls;
#[cfg(target_os = "linux")]
pub use engine_reader::{ControlOfSpeech, EngineReader, ErrorConsumerOfSpeech};
#[cfg(target_os = "linux")]
pub use espeak::cache::hits_cache_espeak;
#[cfg(target_os = "linux")]
pub use espeak::{
    ConfigurationEspeak, ControlSpeech, ErrorConsumerSpeech, ErrorControlSpeech, ErrorEngineSpeech,
    Espeak, FailureSynthesis, blocks_of_speech, hours_speech, request_ipa_daniela, start_spelling,
    take_new_order, without_activity,
};
#[cfg(target_os = "linux")]
pub use piper_engine::{
    AcceleratorDaniela, CardVoice, ControlPiper, ErrorPiperEngine, ModelsDaniela, OpenVinoDevice,
    PartsModel, Piper, can_shorten_daniela,
};
#[cfg(target_os = "linux")]
pub use rhvoice::{Rhvoice, RhvoiceVoice};

#[cfg(target_os = "linux")]
pub use phonemes::{ErrorPhonemes, FailurePhonemes, IdPhonemes, StatePhonemes};

#[cfg(target_os = "linux")]
pub use ffi_espeak::SettingEspeak;

pub mod piper;

/// The voices that the user downloads and leaves in a folder.
pub mod voice_folder;

mod trim_final;
pub use trim_final::{StepFinal, TrimSilenceFinal};

mod trim_silence;
pub use trim_silence::TrimSilenceInitial;

mod dictionary_load;
pub use dictionary_load::{DataDictionary, ErrorLoadDictionary};

mod dictionaries_load;
pub use dictionaries_load::{
    ErrorLoadDictionaries, LoadsDictionaries, PathDictionaryApplication, ProfileDictionaryLoaded,
    SourceDictionary,
};

/// Immutable package of Daniela clips, format 1.
pub mod package_daniela;
