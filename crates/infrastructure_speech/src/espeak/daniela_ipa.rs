//! Bounded conversion of clauses to IPA adapted for Daniela.
use std::ffi::CStr;
use std::ops::ControlFlow;

use super::Espeak;
use crate::phonemes::{CAPACITY_PHONEMES, ErrorPhonemes, IdPhonemes, ModePhonemes};
use crate::piper::adapt_in;
use ffi_espeak::{EngineEspeak, ErrorEspeak};
use std::time::Instant;

/// Requests IPA for Daniela, with terminators and NFD normalization. Shares the queue, the
/// identifier and the pickup of `solicitar_fonemas`.
///
/// # Errors
/// Returns the same admission errors as `solicitar_fonemas`.
pub fn request_ipa_daniela(
    engine: &mut Espeak,
    spoken_text: &str,
    deadline: Instant,
) -> Result<IdPhonemes, ErrorPhonemes> {
    engine.request_phonemes_mode(spoken_text, deadline, ModePhonemes::Daniela)
}

pub(super) fn phonemize(
    engine: &mut EngineEspeak,
    spoken_text: &CStr,
    destination: &mut [u8],
    keep_going: &mut dyn FnMut() -> bool,
) -> Result<usize, ErrorEspeak> {
    let mut area = [0; CAPACITY_PHONEMES];
    let mut converter = Adapter::new_item(destination);
    let outcome =
        engine.phonemize_clauses(spoken_text, &mut area, keep_going, |clause| match converter
            .add_to_end(clause.ipa, clause.terminator)
        {
            Ok(true) => ControlFlow::Continue(()),
            Ok(false) => ControlFlow::Break(Ok(())),
            Err(error) => ControlFlow::Break(Err(error)),
        })?;
    match outcome {
        ControlFlow::Break(Err(error)) => Err(error),
        _ => Ok(converter.sequence_length),
    }
}

struct Adapter<'a> {
    destination: &'a mut [u8],
    sequence_length: usize,
    clean: String,
    prepared_item: String,
}
impl<'a> Adapter<'a> {
    fn new_item(destination: &'a mut [u8]) -> Self {
        Self {
            destination,
            sequence_length: 0,
            clean: String::new(),
            prepared_item: String::new(),
        }
    }
    // `false` when the clause does not fit. A text that lasts longer is spoken up to there.
    fn add_to_end(&mut self, ipa: &str, terminator: i32) -> Result<bool, ErrorEspeak> {
        adapt_in(ipa, terminator, &mut self.clean, &mut self.prepared_item)
            .map_err(|_| ErrorEspeak::PhonemesInvalid)?;
        let end_point = self.sequence_length + self.prepared_item.len();
        let Some(room) = self.destination.get_mut(self.sequence_length..end_point) else {
            return Ok(false);
        };
        room.copy_from_slice(self.prepared_item.as_bytes());
        self.sequence_length = end_point;
        Ok(true)
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;
    #[test]
    fn preserves_clauses_and_normalizes_without_overflow() {
        let mut bytes = [0; 32];
        let mut adapter = Adapter::new_item(&mut bytes);
        assert!(adapter.add_to_end("á", 0x0004_1014).unwrap());
        assert!(adapter.add_to_end("si", 0x0008_2028).unwrap());
        let sequence_length = adapter.sequence_length;
        assert_eq!(
            std::str::from_utf8(&bytes[..sequence_length]).unwrap(),
            "a\u{301}, si?"
        );
        let mut compact_object = [0; 1];
        let mut adapter = Adapter::new_item(&mut compact_object);
        assert!(!adapter.add_to_end("si", 0x0008_0028).unwrap());
        assert_eq!(adapter.sequence_length, 0);
        assert!(matches!(
            adapter.add_to_end("(x", 0x0008_0028),
            Err(ErrorEspeak::PhonemesInvalid)
        ));
    }
}
