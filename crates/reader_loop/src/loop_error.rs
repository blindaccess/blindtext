//! Why the loop cannot go on.

use std::{fmt, io};

use application_layer::SpeechRefusal;
use application_layer::keyboard_port::KeyboardUnreachable;
use application_layer::queries::QueryRefusal;
use application_layer::voice_port::VoiceBroken;

/// A part of the reader does not work any more. The reader ends, and its service starts it again.
#[derive(Debug, thiserror::Error)]
pub enum LoopError {
    /// The voice or its sound.
    #[error(transparent)]
    Voice(#[from] VoiceBroken),
    /// The voice did not take a phrase, and nothing can be done about it.
    #[error(transparent)]
    Phrase(#[from] SpeechRefusal),
    #[error(transparent)]
    Keyboard(#[from] KeyboardUnreachable),
    #[error(transparent)]
    Applications(#[from] QueryRefusal),
    /// The signals of the process, or the service that runs it.
    #[error("loop.service: {0}")]
    AppQueries(#[from] io::Error),
    /// A phrase could not be written.
    #[error("loop.text: {0}")]
    Text(#[from] fmt::Error),
}
