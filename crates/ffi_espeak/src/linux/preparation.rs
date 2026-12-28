//! Initialization and adoption of the exclusive cycle.
use std::ffi::{CStr, c_int};
use std::ptr;
use std::sync::atomic::Ordering;

use super::selection::SpeechRestore;
use super::{
    API, Api, CLAIMED, EngineEspeak, ErrorEspeak, PreparationEspeak, SETTINGS_INITIAL, State,
    callback, catalog, health_pcm, inspect_state,
};

/// Built-in voices supported at startup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InitialVoice {
    #[default]
    Spanish,
    English,
    /// The one that a neural voice needs for its phonemes.
    Of(LabelEspeak),
}

impl InitialVoice {
    pub(super) fn name(&self) -> &CStr {
        match self {
            Self::Spanish => c"es-419",
            Self::English => c"en-us",
            Self::Of(label) => label.name(),
        }
    }
}

/// The most bytes of a language of eSpeak, such as `en-gb-x-rp`, with its zero.
const LABEL_BYTES: usize = 32;

/// A language of eSpeak, by its label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LabelEspeak([u8; LABEL_BYTES]);

impl LabelEspeak {
    /// Accepts what the labels of eSpeak have: letters, digits, hyphens and low lines.
    #[must_use]
    pub fn new(label: &str) -> Option<Self> {
        let valid = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
        if label.is_empty() || label.len() >= LABEL_BYTES || !label.bytes().all(valid) {
            return None;
        }
        let mut bytes = [0; LABEL_BYTES];
        bytes[..label.len()].copy_from_slice(label.as_bytes());
        Some(Self(bytes))
    }

    // The last byte is always zero, so the text always ends.
    fn name(&self) -> &CStr {
        CStr::from_bytes_until_nul(&self.0).unwrap_or(c"")
    }
}

impl PreparationEspeak {
    /// output chunk requested from espeak by default, in milliseconds.
    pub const CHUNK_MS_PER_OMISSION: u32 = 60;
    /// smallest output chunk accepted, in milliseconds.
    pub const CHUNK_MS_MINIMUM: u32 = 10;
    /// largest output chunk accepted, in milliseconds.
    pub const CHUNK_MS_MAXIMUM: u32 = 60;

    /// must run before creating threads that may use locale. synthesizes and discards a complete
    /// sentinel before delivering the preparation; requires non-silent PCM with a five-second limit
    /// on samples. may reserve in C and warms up the synthesizer, outside the real-time path. the
    /// limit does not interrupt a blocked C call nor certify audible sound.
    ///
    /// # Errors
    /// returns load, initialization, voice, frequency or PCM health errors; a failure consumes the
    /// cycle and does not deliver an adoptable preparation. in partial initialization the c
    /// resources are quarantined until the process exits.
    pub fn new_instance() -> Result<Self, ErrorEspeak> {
        Self::new_with_chunk(Self::CHUNK_MS_PER_OMISSION)
    }

    /// same as [`PreparacionEspeak::nueva`] with the requested output chunk, of 10 to 60 ms.
    ///
    /// # Errors
    /// those of `nueva` and [`ErrorEspeak::Trozo`] if the chunk is out of range; an invalid chunk
    /// does not claim the cycle.
    pub fn new_with_chunk(chunk_ms: u32) -> Result<Self, ErrorEspeak> {
        Self::with_initial_voice(chunk_ms, InitialVoice::Spanish)
    }

    /// Starts eSpeak with a built-in voice, falling back to Spanish if it does not have it.
    ///
    /// # Errors
    /// Returns the same errors as [`Self::new_with_chunk`].
    pub fn with_initial_voice(chunk_ms: u32, voice: InitialVoice) -> Result<Self, ErrorEspeak> {
        if !(Self::CHUNK_MS_MINIMUM..=Self::CHUNK_MS_MAXIMUM).contains(&chunk_ms) {
            return Err(ErrorEspeak::AudioChunk(chunk_ms));
        }
        CLAIMED
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| ErrorEspeak::CycleClaimed)?;
        let loaded = Api::load_data()?;
        let api = API.get_or_init(|| loaded);
        let current_status = initialize(api, chunk_ms, voice)?;
        let current_status =
            health_pcm::validate_value(current_status).map_err(ErrorEspeak::HealthPreparation)?;
        Ok(Self {
            current_status,
            catalog: catalog::StateCatalog::Pending,
        })
    }
    /// Changes to another voice before the first phrase. Tells whether eSpeak has it; without it,
    /// the one of before goes on.
    #[must_use]
    pub fn speak_in(&mut self, voice: InitialVoice) -> bool {
        let state = &mut self.current_status;
        // SAFETY: this preparation owns the cycle, and the name is a text that ends in zero.
        let outcome = unsafe { (state.api.voice)(voice.name().as_ptr()) };
        let is_there = inspect_state("voz inicial", outcome).is_ok();
        if is_there {
            state.voice = SpeechRestore::Initial(voice);
        }
        is_there
    }

    #[must_use]
    pub fn adopt(self) -> EngineEspeak {
        EngineEspeak::from_state(self.current_status)
    }
}

/// calls espeak and leaves the state ready to validate; the cycle has already been claimed.
fn initialize(api: &'static Api, chunk_ms: u32, voice: InitialVoice) -> Result<State, ErrorEspeak> {
    let chunk = c_int::try_from(chunk_ms).map_err(|_| ErrorEspeak::AudioChunk(chunk_ms))?;
    let mut current_status = State {
        api,
        chunk_ms: chunk,
        frequency: 0,
        ready_for_close: false,
        voice: SpeechRestore::Initial(InitialVoice::Spanish),
    };
    // SAFETY: the cycle was claimed before any call; the context starts null.
    unsafe {
        (api.file_path)(ptr::null());
        let mut context = ptr::null_mut();
        let outcome = (api.initialize)(&raw mut context);
        (api.clear_context)(&raw mut context);
        inspect_state("inicializar", outcome)?;
        inspect_state("salida", (api.output_result)(1, chunk, ptr::null()))?;
        current_status.ready_for_close = true;
        (api.callback)(Some(callback));
        let selected = if voice != InitialVoice::Spanish
            && inspect_state("voz pedida", (api.voice)(voice.name().as_ptr())).is_ok()
        {
            voice
        } else {
            let spanish = InitialVoice::Spanish;
            inspect_state("voz es-419", (api.voice)(spanish.name().as_ptr()))?;
            spanish
        };
        current_status.voice = SpeechRestore::Initial(selected);
        for setting in SETTINGS_INITIAL {
            let (object_name, parameter, _, _) = setting.parameter.limits();
            inspect_state(
                object_name,
                (api.parameter)(parameter, setting.input_value, 0),
            )?;
        }
        let frequency = (api.frequency)();
        current_status.frequency = u32::try_from(frequency)
            .ok()
            .filter(|f| *f > 0)
            .ok_or(ErrorEspeak::Frequency(frequency))?;
    }
    Ok(current_status)
}

#[cfg(test)]
mod test_suite {
    use super::{LabelEspeak, PreparationEspeak};
    use crate::linux::ErrorEspeak;

    #[test]
    fn default_chunking_preserves_previous_behavior() {
        assert_eq!(
            (
                PreparationEspeak::CHUNK_MS_MINIMUM,
                PreparationEspeak::CHUNK_MS_MAXIMUM,
                PreparationEspeak::CHUNK_MS_PER_OMISSION,
            ),
            (10, 60, 60)
        );
    }

    // A label keeps its text, and one that eSpeak could not have is refused.
    #[test]
    fn a_label_is_a_language_of_espeak() {
        for label in ["es", "es-419", "en-gb-x-rp"] {
            let name = LabelEspeak::new(label).unwrap();
            assert_eq!(name.name().to_str(), Ok(label));
        }
        for label in ["", "es\0", "../es", "es+f2", "ñ", &"e".repeat(32)] {
            assert_eq!(LabelEspeak::new(label), None, "{label}");
        }
    }

    #[test]
    fn out_of_range_chunk_does_not_claim_cycle() {
        for audio_chunk in [0, 9, 61, 1_000] {
            assert!(matches!(
                PreparationEspeak::new_with_chunk(audio_chunk),
                Err(ErrorEspeak::AudioChunk(declined)) if declined == audio_chunk
            ));
        }
    }
}
