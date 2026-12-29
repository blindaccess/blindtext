//! The reader's engine, with a common synthesis and cut contract.
//!
//! In mixed voice, ordinary announcements go through eSpeak and long-reading orders through
//! Daniela. eSpeak's times keep the ID the reader sees.
//!
//! Daniela's errors are translated to [`ErrorEngineSpeech`] so that `SpeechOutput` treats both engines the
//! same: a full queue and long text keep their meaning; anything else is a dead engine, because
//! Daniela's worker only fails when it can no longer synthesize.

use std::thread::Thread;

use application_layer::{ChunkSpeech, CutoffImmediate, SpeechEngine, voice_port::HoursSpeech};
use domain::{KeyClipCharacter, Priority};
use thiserror::Error;

use crate::Rhvoice;
pub use crate::engine_mixed::{ControlMixed, EngineMixed};
use crate::espeak::{
    ControlSpeech, ErrorConsumerSpeech, ErrorControlSpeech, ErrorEngineSpeech, Espeak,
};
use crate::piper_engine::{ControlPiper, ErrorPiperEngine, Piper};

/// Why the thread that waits for the PCM could not be registered.
#[derive(Debug, Error)]
pub enum ErrorConsumerOfSpeech {
    #[error("voz.consumidor_espeak")]
    Espeak(#[source] ErrorConsumerSpeech),
    #[error("voz.consumidor_daniela")]
    Daniela(#[source] ErrorPiperEngine),
}

/// The chosen engine.
// It is created once and moved once when mounting; a box would add an indirection on every
// `synthesize` of the fast path, so the size difference between variants is accepted.
#[allow(clippy::large_enum_variant)]
pub enum EngineReader {
    /// eSpeak, the usual one.
    Espeak(Espeak),
    /// Daniela High with Piper and ONNX Runtime.
    Daniela(Piper),
    /// eSpeak or a smaller Piper voice to navigate, and Daniela to read.
    Mixed(Box<EngineMixed>),
    /// Mateo, the Latin American Spanish voice of `RHVoice`.
    Rhvoice(Rhvoice),
}

/// The cut control of the chosen engine.
#[derive(Clone)]
pub enum ControlOfSpeech {
    Espeak(ControlSpeech),
    Daniela(ControlPiper),
    Mixed(ControlMixed),
}

impl ControlOfSpeech {
    /// A new cut: whatever is pending stops being valid.
    ///
    /// # Errors
    /// The eSpeak engine closed or exhausted its generations.
    pub fn cut_off(&self) -> Result<(), ErrorControlSpeech> {
        match self {
            Self::Espeak(control) => control.cut_off(),
            // Daniela's cut can only fail if the engine died; what is pending is no longer valid.
            Self::Daniela(control) => control
                .cut_off()
                .map_err(|_| ErrorControlSpeech::ClosedItem),
            Self::Mixed(control) => control.cut_off(),
        }
    }
}

impl CutoffImmediate for ControlOfSpeech {
    type Error = ErrorControlSpeech;

    fn cut_off(&self) -> Result<(), Self::Error> {
        ControlOfSpeech::cut_off(self)
    }
}

impl EngineReader {
    /// The engine's cut control.
    #[must_use]
    pub fn control(&self) -> ControlOfSpeech {
        match self {
            Self::Espeak(engine) | Self::Rhvoice(Rhvoice(engine)) => {
                ControlOfSpeech::Espeak(engine.control())
            }
            Self::Daniela(engine) => ControlOfSpeech::Daniela(engine.control()),
            Self::Mixed(engine) => ControlOfSpeech::Mixed(engine.control()),
        }
    }

    /// The PCM frequency, in Hz.
    #[must_use]
    pub fn frequency(&self) -> u32 {
        match self {
            Self::Espeak(engine) | Self::Rhvoice(Rhvoice(engine)) => engine.frequency(),
            Self::Daniela(engine) => engine.frequency(),
            Self::Mixed(engine) => engine.frequency(),
        }
    }

    /// The number of the last accepted order.
    #[must_use]
    pub fn last_order(&self) -> u64 {
        match self {
            Self::Espeak(engine) | Self::Rhvoice(Rhvoice(engine)) => engine.last_order(),
            Self::Daniela(engine) => engine.last_order(),
            Self::Mixed(engine) => engine.last_order(),
        }
    }

    /// Registers the thread that waits for the PCM, so that the engine wakes it when publishing.
    ///
    /// # Errors
    /// The engine rejected the registration.
    pub fn register_consumer(&self, threadlet: Thread) -> Result<(), ErrorConsumerOfSpeech> {
        match self {
            Self::Espeak(engine) | Self::Rhvoice(Rhvoice(engine)) => engine
                .register_consumer(threadlet)
                .map_err(ErrorConsumerOfSpeech::Espeak),
            Self::Daniela(engine) => engine
                .register_consumer(threadlet)
                .map_err(ErrorConsumerOfSpeech::Daniela),
            Self::Mixed(engine) => engine.register_consumer(threadlet),
        }
    }

    /// `true` if no order remains to process and no PCM remains to deliver.
    #[must_use]
    pub fn without_activity(&self) -> bool {
        match self {
            Self::Espeak(engine) | Self::Rhvoice(Rhvoice(engine)) => {
                crate::espeak::without_activity(engine)
            }
            Self::Daniela(engine) => engine.without_activity(),
            Self::Mixed(engine) => engine.without_activity(),
        }
    }

    /// Takes PCM from a single order per call.
    ///
    /// # Errors
    /// Returns the failure of the engine or of the order.
    pub fn synthesize_per_order(
        &mut self,
        destination: &mut [f32],
    ) -> Result<ChunkSpeech, ErrorEngineSpeech> {
        match self {
            Self::Espeak(engine) | Self::Rhvoice(Rhvoice(engine)) => {
                engine.synthesize_per_order(destination)
            }
            Self::Daniela(engine) => engine
                .synthesize_per_order(destination)
                .map_err(failure_of_daniela),
            Self::Mixed(engine) => engine.synthesize(destination),
        }
    }

    /// `true` if the last read began delivering samples of a new order.
    #[must_use]
    pub fn take_new_order(&mut self) -> bool {
        match self {
            Self::Espeak(engine) | Self::Rhvoice(Rhvoice(engine)) => {
                crate::espeak::take_new_order(engine)
            }
            Self::Daniela(engine) => engine.take_new_order(),
            Self::Mixed(engine) => engine.take_start().is_some(),
        }
    }
}

/// Builds the mixed voice when eSpeak and Daniela share the sample rate; otherwise keeps eSpeak.
/// A navigation voice with another rate is dropped, and eSpeak navigates.
#[must_use]
pub fn combine_engines(espeak: Espeak, piper: Piper, navigation: Option<Piper>) -> EngineReader {
    if espeak.frequency() != piper.frequency() {
        return EngineReader::Espeak(espeak);
    }
    let navigation = navigation.filter(|voice| voice.frequency() == piper.frequency());
    EngineReader::Mixed(Box::new(EngineMixed::new(espeak, piper, navigation)))
}

/// Queues long-reading text with the configured engine.
///
/// # Errors
/// The engine rejected the text, or the queue is full.
pub fn begin_reading(
    engine: &mut EngineReader,
    spoken_text: &str,
) -> Result<(), ErrorEngineSpeech> {
    match engine {
        EngineReader::Mixed(engine) => engine.begin_reading(spoken_text),
        _ => engine.launch(spoken_text, Priority::Enqueue),
    }
}

/// Prepares without sound a phrase that may come next. Only Daniela is slow enough to need it.
pub fn anticipate(engine: &mut EngineReader, spoken_text: &str) {
    if let EngineReader::Daniela(engine) = engine {
        engine.anticipate(spoken_text);
    }
}

/// Identity of the most recent start. To observe all of them, query after each synthesis.
#[must_use]
pub fn take_start_order(engine: &mut EngineReader) -> Option<u64> {
    match engine {
        EngineReader::Espeak(engine) | EngineReader::Rhvoice(Rhvoice(engine)) => {
            crate::espeak::take_start_order(engine)
        }
        EngineReader::Daniela(engine) => engine.take_start_order(),
        EngineReader::Mixed(engine) => engine.take_start(),
    }
}

/// Queues the echo with its key and the usual interrupt priority.
///
/// # Errors
/// Propagates the rejection of the text or of the engine's queue.
pub fn start_echo(
    engine: &mut EngineReader,
    spoken_text: &str,
    clip: KeyClipCharacter,
) -> Result<(), ErrorEngineSpeech> {
    match engine {
        EngineReader::Daniela(engine) => engine
            .start_echo(spoken_text, clip)
            .map_err(failure_of_daniela),
        _ => engine.launch(spoken_text, Priority::Interrupt),
    }
}

/// blocks published by the worker, and how many of them go whole in zero. Daniela does not publish
/// identified blocks: zero and zero. It is a function and not a method, so as not to exceed the
/// public method limit of the type.
#[must_use]
pub fn blocks_of_speech(engine: &EngineReader) -> (u64, u64) {
    match engine {
        EngineReader::Espeak(engine) | EngineReader::Rhvoice(Rhvoice(engine)) => {
            crate::espeak::blocks_of_speech(engine)
        }
        EngineReader::Daniela(_) => (0, 0),
        EngineReader::Mixed(engine) => engine.blocks_of_speech(),
    }
}

/// The worker's times per order, for the report; empty with Daniela.
#[must_use]
pub fn hours_speech(engine: &EngineReader) -> Vec<HoursSpeech> {
    match engine {
        EngineReader::Espeak(engine) | EngineReader::Rhvoice(Rhvoice(engine)) => {
            crate::espeak::hours_speech(engine)
        }
        EngineReader::Daniela(_) => Vec::new(),
        EngineReader::Mixed(engine) => engine.hours_speech(),
    }
}

/// Daniela's error, with the meaning that `SpeechOutput` already knows.
fn failure_of_daniela(error: ErrorPiperEngine) -> ErrorEngineSpeech {
    match error {
        ErrorPiperEngine::AnnouncementFailed { id, source_object } => {
            ErrorEngineSpeech::AnnouncementPiper { id, source_object }
        }
        ErrorPiperEngine::QueueFull => ErrorEngineSpeech::QueueFull,
        ErrorPiperEngine::Busy => ErrorEngineSpeech::Busy,
        ErrorPiperEngine::TextContent => ErrorEngineSpeech::TextLong,
        ErrorPiperEngine::IdentifiersExhausted => ErrorEngineSpeech::IdentifiersExhausted,
        _ => ErrorEngineSpeech::Disconnected,
    }
}

impl SpeechEngine for EngineReader {
    type Error = ErrorEngineSpeech;

    fn launch(&mut self, spoken_text: &str, precedence: Priority) -> Result<(), Self::Error> {
        match self {
            Self::Espeak(engine) | Self::Rhvoice(Rhvoice(engine)) => {
                engine.launch(spoken_text, precedence)
            }
            Self::Daniela(engine) => engine
                .launch(spoken_text, precedence)
                .map_err(failure_of_daniela),
            Self::Mixed(engine) => engine.launch(spoken_text, precedence),
        }
    }

    fn synthesize(&mut self, destination: &mut [f32]) -> Result<ChunkSpeech, Self::Error> {
        match self {
            Self::Espeak(engine) | Self::Rhvoice(Rhvoice(engine)) => engine.synthesize(destination),
            Self::Daniela(engine) => engine.synthesize(destination).map_err(failure_of_daniela),
            Self::Mixed(engine) => engine.synthesize(destination),
        }
    }

    fn cancel(&mut self) -> Result<(), Self::Error> {
        match self {
            Self::Espeak(engine) | Self::Rhvoice(Rhvoice(engine)) => engine.cancel(),
            Self::Daniela(engine) => engine.cancel().map_err(failure_of_daniela),
            Self::Mixed(engine) => engine.cancel(),
        }
    }
}
