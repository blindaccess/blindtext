//! Phonemization reuses the eSpeak thread and wakes the loop when it finishes.

use std::time::{Duration, Instant};

use domain::Priority;

use super::orders::TypeOrder;
use super::{Active, EngineMixed, Synthesis, neural_voice};
use crate::phonemes::CAPACITY_PHONEMES;
use crate::{
    ErrorEngineSpeech, ErrorPhonemes, Espeak, IdPhonemes, Piper, StatePhonemes, request_ipa_daniela,
};

pub(super) struct Phonemizer {
    destination: Box<[u8; CAPACITY_PHONEMES]>,
}

impl Phonemizer {
    pub(super) fn new() -> Self {
        Self {
            destination: Box::new([0; CAPACITY_PHONEMES]),
        }
    }

    pub(super) fn launch(
        espeak: &mut Espeak,
        id: u64,
        spoken_text: &str,
    ) -> Result<IdPhonemes, ErrorEngineSpeech> {
        let deadline = Instant::now() + Duration::from_secs(30);
        request_ipa_daniela(espeak, spoken_text, deadline)
            .map_err(|source_object| failure_ipa(id, source_object))
    }

    pub(super) fn cancel(&mut self, espeak: &mut Espeak, submission: IdPhonemes) {
        // The mark may have changed before the loop adopts the cut. Collecting removes the
        // cancelled request from the front.
        let _ = espeak.cancel_phonemes(submission);
        let _ = espeak.collect_phonemes(submission, self.destination.as_mut_slice());
    }

    /// The IPA of the order, or `None` while eSpeak works on it.
    pub(super) fn collect(
        &mut self,
        espeak: &mut Espeak,
        id: u64,
        submission: IdPhonemes,
    ) -> Result<Option<&str>, ErrorEngineSpeech> {
        let sequence_length =
            match espeak.collect_phonemes(submission, self.destination.as_mut_slice()) {
                Ok(StatePhonemes::Pending) => return Ok(None),
                Ok(StatePhonemes::Ready { sequence_length }) => sequence_length,
                Err(source_object) => {
                    if matches!(source_object, ErrorPhonemes::BufferSmall { .. }) {
                        self.cancel(espeak, submission);
                    }
                    return Err(failure_ipa(id, source_object));
                }
            };
        self.destination
            .get(..sequence_length)
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .map(Some)
            .ok_or(ErrorEngineSpeech::Protocol)
    }
}

impl EngineMixed {
    // Ask for the phonemes of the portion that comes now.
    pub(super) fn read_portion(
        &mut self,
        id: u64,
        target: TypeOrder,
    ) -> Result<Synthesis, ErrorEngineSpeech> {
        let request = Phonemizer::launch(&mut self.espeak, id, self.portions.current())?;
        Ok(Synthesis::Phonemes(request, target))
    }

    // Give the phonemes to their voice once they come. If they had no room, half of the text goes first.
    pub(super) fn hand_over(
        &mut self,
        active: &mut Active,
        submission: IdPhonemes,
        target: TypeOrder,
    ) -> Result<(), ErrorEngineSpeech> {
        let answer = self
            .phonemizer
            .collect(&mut self.espeak, active.id, submission);
        match answer {
            Ok(None) => {}
            Ok(Some(ipa)) => {
                let voice = neural_voice(&mut self.piper, &mut self.navigation, target);
                speak(voice, active.id, ipa)?;
                active.synthesis = Synthesis::Neural(target);
            }
            Err(error) if is_too_long(&error) && self.portions.halve() => {
                active.synthesis = self.read_portion(active.id, target)?;
            }
            Err(error) => return Err(error),
        }
        Ok(())
    }
}

/// Queues the IPA of an order in the voice that speaks it.
fn speak(voice: &mut Piper, id: u64, ipa: &str) -> Result<(), ErrorEngineSpeech> {
    voice
        .start_ipa_adapted(ipa, Priority::Enqueue)
        .map_err(|source_object| ErrorEngineSpeech::AnnouncementPiper {
            id,
            source_object: Box::new(source_object),
        })
}

// Whether an order failed because its phonemes have no room, so that half of it may have.
fn is_too_long(error: &ErrorEngineSpeech) -> bool {
    matches!(
        error,
        ErrorEngineSpeech::AnnouncementIpa { source_object: ErrorPhonemes::Espeak(failure), .. }
            if failure.is_too_long()
    )
}

fn failure_ipa(id: u64, source_object: ErrorPhonemes) -> ErrorEngineSpeech {
    match source_object {
        ErrorPhonemes::Disconnected => ErrorEngineSpeech::Disconnected,
        _ => ErrorEngineSpeech::AnnouncementIpa { id, source_object },
    }
}
