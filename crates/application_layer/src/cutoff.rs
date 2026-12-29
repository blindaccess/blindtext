//! The cut of the voice and of its sound.

use thiserror::Error;

use crate::{AudioOutput, CutoffImmediate, SpeechEngine};

/// the cut always attempts both destinations, even if the first one fails.
#[derive(Debug, PartialEq, Eq, Error)]
#[error("presentacion.corte_incompleto")]
pub struct ErrorCutoff<V, A> {
    pub voice: Option<V>,
    pub audio: Option<A>,
}

/// Cuts what is being said, in both places.
pub struct CutSpeech;

impl CutSpeech {
    /// Cuts through whoever produces the voice and the sound.
    ///
    /// # Errors
    /// keeps both failures so the caller can recover each destination.
    pub fn execute<V: SpeechEngine, A: AudioOutput>(
        voice: &mut V,
        audio: &mut A,
    ) -> Result<(), ErrorCutoff<V::Error, A::Error>> {
        cut_destinations(|| voice.cancel(), || audio.cut_off())
    }

    /// cuts audio first and then voice without taking the producers.
    /// # Errors
    /// keeps both failures and always tries to cut the voice even if the audio fails.
    pub fn with_controls<V: CutoffImmediate, A: CutoffImmediate>(
        voice: &V,
        audio: &A,
    ) -> Result<(), ErrorCutoff<V::Error, A::Error>> {
        cut_destinations(|| voice.cut_off(), || audio.cut_off())
    }
}

fn cut_destinations<V, A>(
    cut_speech: impl FnOnce() -> Result<(), V>,
    cut_audio: impl FnOnce() -> Result<(), A>,
) -> Result<(), ErrorCutoff<V, A>> {
    let audio = cut_audio().err();
    let voice = cut_speech().err();
    if voice.is_some() || audio.is_some() {
        Err(ErrorCutoff { voice, audio })
    } else {
        Ok(())
    }
}
