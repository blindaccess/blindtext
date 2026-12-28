//! synchronous link of espeak ng for linux.
//!
//! the composition must prepare the engine before creating threads that use locale: espeak modifies
//! `LC_CTYPE` of the process. no other consumer of the process may call the same library directly.
//! only one cycle per process is supported. with `panic=abort` a receiver panic terminates the
//! process. phonemization may reserve memory in c and does not belong to the real-time path.
#![allow(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{
    ClauseEspeak, EngineEspeak, ErrorEspeak, InitialVoice, LabelEspeak, ParametersCurrentEspeak,
    PreparationEspeak, ResultSynthesis, SettingEspeak, query_parameters,
    query_parameters_preparation, separates_clauses,
};

#[cfg(target_os = "linux")]
pub use linux::{
    AgeSpeechEspeak, CatalogVoicesEspeak, CodeErrorCatalogVoices, ErrorCatalogVoices,
    ErrorHealthPcmEspeak, ErrorIdentitySpeechEspeak, ErrorSelectionSpeechEspeak,
    FieldCatalogVoices, GenderSpeechEspeak, LanguageSpeechEspeak, MatchLanguageEspeak,
    PriorityLanguageEspeak, SpeechEspeak,
};
