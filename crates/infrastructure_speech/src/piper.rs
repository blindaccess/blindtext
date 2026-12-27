//! Metadata of the Piper eSpeak subset of a speaker, such as Daniela.
//!
//! `phoneme_id_map` uses a key of a single Unicode scalar, including space. `phoneme_map` and
//! `speaker_id_map` may be omitted or be empty objects. `default_speaker_id` must be zero if
//! present. `vowel_clusters` may be omitted, null or an empty list. Training and model metadata
//! outside this schema are ignored.

mod espeak_phonemes;
mod json;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod message_decoder;
#[cfg(any(target_os = "linux", test))]
mod pieces;
mod serialization;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod serializer;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod warmup;

#[cfg(target_os = "linux")]
pub(crate) use espeak_phonemes::adapt_in;
pub use espeak_phonemes::{ClausePiper, ErrorClausePiper, adapt_clause_espeak};
#[cfg(target_os = "linux")]
pub(crate) use message_decoder::SAMPLES_PER_FRAME;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use message_decoder::{
    AcceptancePcmPiper, CostPiper, DecoderPiper, ErrorDecoderPiper, ErrorRatePiper,
    ErrorStreamPiper, PacePiper, SegmentPiper, StateStreamPiper, StreamSegmentsPiper,
    ValidityPiper, WindowsPiper,
};
#[cfg(target_os = "linux")]
pub(crate) use pieces::pieces;
pub use serialization::ErrorEncodingPiper;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use serializer::{
    AreaEncodingPiper, EncoderPiper, ErrorEncoderPiper, FactorSpeedPiper, FormLatentPiper,
    LatentPiper, OrderEncodingPiper,
};
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use warmup::{ErrorWarmupPiper, warm_daniela};

use std::collections::BTreeMap;

use json::{ConfigurationJson, InferenceJson};

pub(crate) const MAX_BYTES_JSON: usize = 65_536;
const MAX_SYMBOLS_DECLARED: i64 = 4096;
const MAX_ENTRIES_TABLE: usize = 4096;
const MAX_IDS_PER_SYMBOL: usize = 16;
const MAX_BYTES_SPEECH: usize = 128;

// libpiper uses these reserved IDs to delimit and pad the sequences.
const START_PIPER: i64 = 1;
const END_PIPER: i64 = 2;
const PADDING_PIPER: i64 = 0;

/// Error reading or validating the Piper metadata.
#[derive(Debug, thiserror::Error)]
pub enum ErrorConfigurationPiper {
    #[error("voz.piper.limite_json")]
    LimitJson,
    #[error("voz.piper.utf8_invalido")]
    Utf8Invalid,
    #[error("voz.piper.json_invalido")]
    JsonInvalid(#[source] serde_json::Error),
    #[error("voz.piper.esquema_no_soportado")]
    SchemaNoSoportado,
    #[error("voz.piper.frecuencia_invalida")]
    FrequencyInvalidates,
    #[error("voz.piper.voz_espeak_invalida")]
    SpeechEspeakInvalidates,
    #[error("voz.piper.inferencia_invalida")]
    InferenceInvalidates,
    #[error("voz.piper.cantidad_simbolos_invalida")]
    AmountSymbolsInvalidates,
    #[error("voz.piper.ids_fuera_de_rango")]
    IdsOutsideOfRange,
    #[error("voz.piper.marcadores_invalidos")]
    MarkersInvalid,
}

/// Inference scales for generator noise, duration and duration noise.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InferencePiper {
    pub noise_generator: f32,
    pub scale_duration: f32,
    pub noise_duration: f32,
}

/// Validated metadata of a single-speaker Piper eSpeak voice.
#[derive(Debug)]
pub struct ConfigurationPiper {
    frequency_hz: u32,
    speech_espeak: String,
    inference: InferencePiper,
    ids: BTreeMap<char, Vec<i64>>,
}

impl ConfigurationPiper {
    /// Reads a UTF-8 JSON object of up to 65,536 bytes. An omitted phoneme type is read as eSpeak,
    /// and omitted scales take Piper's values (noise 0.667, duration 1.0, duration noise 0.8).
    ///
    /// # Errors
    ///
    /// Rejects schema fields or repeated symbols, shapes outside the subset, and invalid values.
    /// The frequency must be a positive `u32`. The voice accepts up to 128 bytes, with text and no
    /// control characters. The table accepts up to 4096 keys and requires between 3 and 4096
    /// declared symbols. Each key has between 1 and 16 IDs in `0..num_symbols`. The mandatory
    /// markers are `^` with `[1]`, `$` with `[2]` and `_` with `[0]`. The scales must be finite in
    /// `f32`, with positive duration and non-negative noise.
    pub fn desde_json(bytes: &[u8]) -> Result<Self, ErrorConfigurationPiper> {
        if bytes.len() > MAX_BYTES_JSON {
            return Err(ErrorConfigurationPiper::LimitJson);
        }
        let spoken_text =
            std::str::from_utf8(bytes).map_err(|_| ErrorConfigurationPiper::Utf8Invalid)?;
        let configuration =
            json::read_from(spoken_text).map_err(ErrorConfigurationPiper::JsonInvalid)?;
        Self::validate_value(configuration)
    }

    /// Output sample rate declared by the model, in Hz.
    #[must_use]
    pub const fn frequency_hz(&self) -> u32 {
        self.frequency_hz
    }

    /// Name of the voice used by the eSpeak phonemizer.
    #[must_use]
    pub fn speech_espeak(&self) -> &str {
        &self.speech_espeak
    }

    /// Effective inference scales of the voice.
    #[must_use]
    pub const fn inference(&self) -> InferencePiper {
        self.inference
    }

    /// Yields the IDs in the declared order for a symbol.
    #[must_use]
    pub fn ids(&self, symbol: char) -> Option<&[i64]> {
        self.ids.get(&symbol).map(Vec::as_slice)
    }

    fn validate_value(configuration: ConfigurationJson) -> Result<Self, ErrorConfigurationPiper> {
        configuration.validate_schema()?;
        let frequency_hz = configuration.audio.frequency_hz;
        if frequency_hz == 0 {
            return Err(ErrorConfigurationPiper::FrequencyInvalidates);
        }
        let speech_espeak = configuration.espeak.voice;
        if speech_espeak.len() > MAX_BYTES_SPEECH
            || speech_espeak.trim().is_empty()
            || speech_espeak.chars().any(char::is_control)
        {
            return Err(ErrorConfigurationPiper::SpeechEspeakInvalidates);
        }
        let inference = InferencePiper::validate_value(configuration.inference)?;
        validate_table(&configuration.ids, configuration.amount_symbols)?;
        Ok(Self {
            frequency_hz,
            speech_espeak,
            inference,
            ids: configuration.ids,
        })
    }
}

impl InferencePiper {
    fn validate_value(inference: InferenceJson) -> Result<Self, ErrorConfigurationPiper> {
        let noise_generator = scale_extent(inference.noise_generator)?;
        let scale_duration = scale_extent(inference.duration)?;
        let noise_duration = scale_extent(inference.noise_duration)?;
        if scale_duration == 0.0 {
            return Err(ErrorConfigurationPiper::InferenceInvalidates);
        }
        Ok(Self {
            noise_generator,
            scale_duration,
            noise_duration,
        })
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "El tensor de Piper usa f32"
)]
fn scale_extent(input_value: f64) -> Result<f32, ErrorConfigurationPiper> {
    if (0.0..=f64::from(f32::MAX)).contains(&input_value) {
        Ok(input_value as f32)
    } else {
        Err(ErrorConfigurationPiper::InferenceInvalidates)
    }
}

fn validate_table(
    ids: &BTreeMap<char, Vec<i64>>,
    amount_symbols: i64,
) -> Result<(), ErrorConfigurationPiper> {
    if !(3..=MAX_SYMBOLS_DECLARED).contains(&amount_symbols) {
        return Err(ErrorConfigurationPiper::AmountSymbolsInvalidates);
    }
    let range_extent = 0..amount_symbols;
    if ids.values().flatten().any(|id| !range_extent.contains(id)) {
        return Err(ErrorConfigurationPiper::IdsOutsideOfRange);
    }
    for (symbol, id) in [('^', START_PIPER), ('$', END_PIPER), ('_', PADDING_PIPER)] {
        if ids.get(&symbol).map(Vec::as_slice) != Some([id].as_slice()) {
            return Err(ErrorConfigurationPiper::MarkersInvalid);
        }
    }
    Ok(())
}
