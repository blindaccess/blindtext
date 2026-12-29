//! Explicit selection during preparation and identity check of C.
use std::ffi::{CStr, CString};

use thiserror::Error;

use super::preparation::InitialVoice;

use super::{
    Api, ErrorCatalogVoices, ErrorEspeak, ErrorHealthPcmEspeak, PreparationEspeak,
    SETTINGS_INITIAL, SpeechEspeak, health_pcm, inspect_state, parameters,
};

/// The identity returned by C could not be copied or does not match the one requested.
#[derive(Debug, Error)]
pub enum ErrorIdentitySpeechEspeak {
    #[error("espeak.identidad_voz.nulo")]
    NullValue,
    #[error("espeak.identidad_voz.distinta")]
    Different,
    #[error("espeak.identidad_voz.sin_terminacion")]
    WithoutTermination,
}

/// An error consumes the preparation and does not return a reusable owner.
#[derive(Debug, Error)]
pub enum ErrorSelectionSpeechEspeak {
    #[error("espeak.seleccion.catalogo: {0}")]
    Catalog(#[from] ErrorCatalogVoices),
    #[error("espeak.seleccion.candidato_no_admitido")]
    CandidateNoAdmitted,
    #[error("espeak.seleccion.nombre_ambiguo")]
    NameAmbiguous,
    #[error("espeak.seleccion.backend: {0}")]
    Backend(#[from] ErrorEspeak),
    #[error("espeak.seleccion.identidad: {0}")]
    Identity(#[from] ErrorIdentitySpeechEspeak),
    #[error("espeak.seleccion.salud: {0}")]
    Health(#[source] ErrorHealthPcmEspeak),
}

pub(super) enum SpeechRestore {
    Initial(InitialVoice),
    Chosen {
        name_c: CString,
        object_name: String,
        identifier: String,
    },
}

impl SpeechRestore {
    pub(super) fn object_name(&self) -> &CStr {
        match self {
            Self::Initial(voice) => voice.name(),
            Self::Chosen { name_c, .. } => name_c,
        }
    }

    pub(super) fn verify_project(&self, api: &Api) -> Result<(), ErrorIdentitySpeechEspeak> {
        match self {
            Self::Initial(_) => Ok(()),
            Self::Chosen {
                object_name,
                identifier,
                ..
            } => {
                // SAFETY: exclusive owner and live library; it is copied before another C call.
                let current_item = unsafe { (api.speech_current)() };
                // SAFETY: the backend guarantees a valid or null espeak_VOICE.
                let current_item = unsafe { copy_identity(current_item)? };
                compare_identity(&current_item, object_name, identifier)
            }
        }
    }
}

impl PreparationEspeak {
    /// Selects a voice from the snapshot during preparation. Consumes the owner even on failure.
    /// Only admits the exact labels `es-419` and `en-us`; the discarded sentinel may reject a voice
    /// that does not generate a signal with "a". It does not certify intelligibility.
    /// # Errors
    /// Returns request, backend, identity or health errors without delivering the preparation.
    pub fn select_speech(
        mut self,
        voice: &SpeechEspeak,
    ) -> Result<Self, ErrorSelectionSpeechEspeak> {
        let catalog = self.catalog_voices()?;
        validate_candidate(voice, catalog.voices())?;
        let name_c = CString::new(voice.object_name())
            .map_err(|_| ErrorSelectionSpeechEspeak::CandidateNoAdmitted)?;
        let selection = SpeechRestore::Chosen {
            name_c,
            object_name: voice.object_name().to_owned(),
            identifier: voice.identifier().to_owned(),
        };
        let api = self.current_status.api;
        // SAFETY: preparation is the exclusive owner, outside synthesis and callback.
        inspect_state("seleccionar.voz", unsafe {
            (api.voice)(selection.object_name().as_ptr())
        })?;
        selection.verify_project(api)?;
        // SAFETY: queried during exclusive preparation, after selecting the voice.
        let frequency = unsafe { (api.frequency)() };
        if u32::try_from(frequency).ok() != Some(self.current_status.frequency) {
            return Err(ErrorEspeak::Frequency(frequency).into());
        }
        parameters::apply_parameters(api, &SETTINGS_INITIAL, "seleccionar.parametro")?;
        self.current_status = health_pcm::validate_value(self.current_status)
            .map_err(ErrorSelectionSpeechEspeak::Health)?;
        parameters::apply_parameters(api, &SETTINGS_INITIAL, "seleccionar.restaurar")?;
        self.current_status.voice = selection;
        Ok(self)
    }
}

pub(super) fn validate_candidate(
    voice: &SpeechEspeak,
    voices: &[SpeechEspeak],
) -> Result<(), ErrorSelectionSpeechEspeak> {
    if !name_admitted(voice.object_name()) || !identifier_and_language_admitted(voice) {
        return Err(ErrorSelectionSpeechEspeak::CandidateNoAdmitted);
    }
    if amount_names(voice.object_name(), voices) != 1 {
        return Err(ErrorSelectionSpeechEspeak::NameAmbiguous);
    }
    Ok(())
}

fn name_admitted(object_name: &str) -> bool {
    let bytes = object_name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 39
        && bytes
            .iter()
            .all(|b| (0x20..=0x7e).contains(b) && !matches!(b, b'+' | b'/' | b'\\'))
}

fn identifier_and_language_admitted(voice: &SpeechEspeak) -> bool {
    let id = voice.identifier();
    !id.is_empty()
        && id.len() <= 39
        && voice
            .languages()
            .iter()
            .any(|i| matches!(i.accessible_label(), "es-419" | "en-us"))
}

fn amount_names(object_name: &str, voices: &[SpeechEspeak]) -> usize {
    voices
        .iter()
        .filter(|v| v.object_name().eq_ignore_ascii_case(object_name))
        .count()
}

struct TextIdentity {
    bytes: [u8; 40],
    sequence_length: usize,
}

impl TextIdentity {
    fn view(&self) -> &[u8] {
        &self.bytes[..self.sequence_length]
    }
}

struct Identity {
    object_name: TextIdentity,
    identifier: TextIdentity,
}

unsafe fn copy_identity(
    voice: *const super::api::SpeechC,
) -> Result<Identity, ErrorIdentitySpeechEspeak> {
    // SAFETY: the caller guarantees a valid or null C pointer and readable fields.
    let voice = unsafe { voice.as_ref() }.ok_or(ErrorIdentitySpeechEspeak::NullValue)?;
    // SAFETY: the fields point to valid C strings, or are null.
    let object_name = unsafe { copy_text(voice.object_name)? };
    // SAFETY: there are no mutating C calls between both reads.
    let identifier = unsafe { copy_text(voice.identifier)? };
    Ok(Identity {
        object_name,
        identifier,
    })
}

unsafe fn copy_text(
    pointer: *const std::ffi::c_char,
) -> Result<TextIdentity, ErrorIdentitySpeechEspeak> {
    if pointer.is_null() {
        return Err(ErrorIdentitySpeechEspeak::NullValue);
    }
    let mut spoken_text = TextIdentity {
        bytes: [0; 40],
        sequence_length: 0,
    };
    for item_index in 0..spoken_text.bytes.len() {
        // SAFETY: the caller guarantees valid reading up to NUL or the 40-byte limit. The limit
        // does not guarantee valid memory against a hostile ABI.
        let byte = unsafe { *pointer.cast::<u8>().add(item_index) };
        if byte == 0 {
            spoken_text.sequence_length = item_index;
            return Ok(spoken_text);
        }
        spoken_text.bytes[item_index] = byte;
    }
    Err(ErrorIdentitySpeechEspeak::WithoutTermination)
}

fn compare_identity(
    current_item: &Identity,
    object_name: &str,
    identifier: &str,
) -> Result<(), ErrorIdentitySpeechEspeak> {
    if current_item.object_name.view() == object_name.as_bytes()
        && current_item.identifier.view() == identifier.as_bytes()
    {
        Ok(())
    } else {
        Err(ErrorIdentitySpeechEspeak::Different)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;
    use std::error::Error;

    #[test]
    fn copy_rejects_short_null_and_unterminated_input() {
        // SAFETY: terminated static string, readable up to NUL.
        let truncates = unsafe { copy_text(c"voz".as_ptr()) }.unwrap();
        assert_eq!(truncates.view(), b"voz");
        // SAFETY: the null pointer is rejected before reading it.
        assert!(matches!(
            // SAFETY: null is rejected before any reading.
            unsafe { copy_text(std::ptr::null()) },
            Err(ErrorIdentitySpeechEspeak::NullValue)
        ));
        let without_nul = [b'x'; 40];
        // SAFETY: the 40 bytes are initialized and alive during the copy.
        let error = unsafe { copy_text(without_nul.as_ptr().cast()) }
            .err()
            .unwrap();
        assert!(matches!(
            error,
            ErrorIdentitySpeechEspeak::WithoutTermination
        ));
        let selection = ErrorSelectionSpeechEspeak::Identity(error);
        assert!(selection.source().is_some());
    }

    #[test]
    fn null_or_mismatched_identity_is_fatal_with_source() {
        assert!(matches!(
            // SAFETY: the null pointer is rejected before reading it.
            unsafe { copy_identity(std::ptr::null()) },
            Err(ErrorIdentitySpeechEspeak::NullValue)
        ));
        // SAFETY: the C representation contains only pointers and integers for which zero is valid.
        let mut voice: super::super::api::SpeechC = unsafe { std::mem::zeroed() };
        voice.object_name = c"voz".as_ptr();
        voice.identifier = c"id".as_ptr();
        // SAFETY: pointers to valid and live C strings for the entire copy.
        let identity = unsafe { copy_identity(&raw const voice) }.unwrap();
        assert!(compare_identity(&identity, "voz", "id").is_ok());
        let cause = compare_identity(&identity, "voz", "otro").unwrap_err();
        let error = ErrorEspeak::IdentityRecovery(cause);
        assert!(error.source().is_some());
        assert!(!error.is_of_request());
        assert!(!error.allows_restore());
    }
}
