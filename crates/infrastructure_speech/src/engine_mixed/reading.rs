//! Phonemization reuses the eSpeak thread and wakes the loop when it finishes.

use std::time::{Duration, Instant};

use domain::Priority;

use crate::phonemes::CAPACITY_PHONEMES;
use crate::{
    ErrorEngineSpeech, ErrorPhonemes, Espeak, IdPhonemes, Piper, StatePhonemes, request_ipa_daniela,
};

pub(super) struct Phonemizer {
    destination: Box<[u8; CAPACITY_PHONEMES]>,
}

impl Phonemizer {
    pub(super) fn new_item() -> Self {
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

/// Queues the IPA of an order in the voice that speaks it.
pub(super) fn speak(voice: &mut Piper, id: u64, ipa: &str) -> Result<(), ErrorEngineSpeech> {
    voice
        .start_ipa_adapted(ipa, Priority::Enqueue)
        .map_err(|source_object| ErrorEngineSpeech::AnnouncementPiper {
            id,
            source_object: Box::new(source_object),
        })
}

fn failure_ipa(id: u64, source_object: ErrorPhonemes) -> ErrorEngineSpeech {
    match source_object {
        ErrorPhonemes::Disconnected => ErrorEngineSpeech::Disconnected,
        _ => ErrorEngineSpeech::AnnouncementIpa { id, source_object },
    }
}
