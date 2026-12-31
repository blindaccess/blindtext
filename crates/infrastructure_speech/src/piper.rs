//! Metadata of the Piper voices that take the phonemes of eSpeak, such as Daniela.
//!
//! `phoneme_id_map` uses a key of one Unicode scalar, including space, or a diphthong of a few.
//! `vowel_clusters` says which phonemes are joined as one of those diphthongs. `phoneme_map` may be
//! omitted or be an empty object. `speaker_id_map` gives a name to each speaker. Training and model
//! metadata outside this schema are ignored.

mod espeak_phonemes;
mod json;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod message_decoder;
#[cfg(any(target_os = "linux", test))]
mod pieces;
mod serialization;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod serializer;
#[cfg(any(target_os = "linux", test))]
mod voice_graph;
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
#[cfg(target_os = "linux")]
pub use voice_graph::ErrorVoiceGraph;
#[cfg(target_os = "linux")]
pub(crate) use voice_graph::split_voice;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use warmup::{ErrorWarmupPiper, warm_daniela};

use std::collections::BTreeMap;

use json::{ConfigurationJson, InferenceJson};

/// Vowels that serve to try a voice, from the most common one.
const TRIAL_VOWELS: [&str; 9] = ["a", "ɑ", "ɐ", "æ", "ə", "e", "i", "o", "u"];
/// The longest configuration of a voice.
pub const MAX_BYTES_JSON: usize = 65_536;
const MAX_SYMBOLS_DECLARED: i64 = 4096;
const MAX_ENTRIES_TABLE: usize = 4096;
const MAX_IDS_PER_SYMBOL: usize = 16;
const MAX_SCALARS_SYMBOL: usize = 8;
const MAX_SPEAKERS: u32 = 4096;
const MAX_CLUSTERS: usize = 256;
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
    UnsupportedSchema,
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

/// Validated metadata of a Piper eSpeak voice.
#[derive(Debug)]
pub struct ConfigurationPiper {
    frequency_hz: u32,
    speech_espeak: String,
    inference: InferencePiper,
    ids: BTreeMap<String, Vec<i64>>,
    /// The phonemes that make one sound together, from the longest.
    clusters: Vec<String>,
    /// The names of the speakers in their order, or none in a voice of only one.
    speakers: Vec<String>,
}

impl ConfigurationPiper {
    /// Reads a UTF-8 JSON object of up to 65,536 bytes. An omitted phoneme type is read as eSpeak,
    /// and omitted scales take Piper's values (noise 0.667, duration 1.0, duration noise 0.8).
    ///
    /// # Errors
    ///
    /// Rejects repeated schema fields or symbols, shapes outside the subset, and invalid values.
    /// The frequency must be a positive `u32`. The voice accepts up to 128 bytes, with text and no
    /// control characters. The table accepts up to 4096 keys and requires between 3 and 4096
    /// declared symbols. Each key has between 1 and 16 IDs in `0..num_symbols`. The mandatory
    /// markers are `^` with `[1]`, `$` with `[2]` and `_` with `[0]`. The scales must be finite in
    /// `f32`, with positive duration and non-negative noise.
    pub fn from_json(bytes: &[u8]) -> Result<Self, ErrorConfigurationPiper> {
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
    pub fn ids(&self, symbol: &str) -> Option<&[i64]> {
        self.ids.get(symbol).map(Vec::as_slice)
    }

    /// A sound that this voice knows, to try it: a vowel when it has one.
    pub(crate) fn trial_sound(&self) -> Option<&str> {
        choose_trial_sound(&self.ids)
    }

    /// The names of the speakers in the order of their numbers, or none in a voice of only one.
    #[must_use]
    pub fn speakers(&self) -> &[String] {
        &self.speakers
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
        let speakers = order_speakers(configuration.amount_speakers, configuration.speakers)?;
        let clusters = join_clusters(
            &configuration.combinations_vowels.unwrap_or_default(),
            &configuration.ids,
        )?;
        Ok(Self {
            frequency_hz,
            speech_espeak,
            inference,
            ids: configuration.ids,
            clusters,
            speakers,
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

// The first vowel of the table, or any letter of it.
fn choose_trial_sound(ids: &BTreeMap<String, Vec<i64>>) -> Option<&str> {
    let is_known = |symbol: &str| ids.get(symbol).is_some_and(|ids| !ids.is_empty());
    let vowel = TRIAL_VOWELS.into_iter().find(|vowel| is_known(vowel));
    vowel.or_else(|| {
        let mut symbols = ids.keys().map(String::as_str);
        symbols.find(|symbol| symbol.chars().all(char::is_alphabetic) && is_known(symbol))
    })
}

// The names in the order of their numbers. A speaker without a name takes its number.
fn order_speakers(
    amount: u32,
    names: BTreeMap<String, i64>,
) -> Result<Vec<String>, ErrorConfigurationPiper> {
    if !(1..=MAX_SPEAKERS).contains(&amount) {
        return Err(ErrorConfigurationPiper::UnsupportedSchema);
    }
    if amount == 1 {
        return Ok(Vec::new());
    }
    let mut speakers: Vec<_> = (1..=amount).map(|number| number.to_string()).collect();
    for (name, number) in names {
        let place = usize::try_from(number).ok();
        let slot = place.and_then(|place| speakers.get_mut(place));
        *slot.ok_or(ErrorConfigurationPiper::UnsupportedSchema)? = name;
    }
    tell_apart(&mut speakers);
    Ok(speakers)
}

// Add its number to a name that an earlier speaker has, with these capitals or others.
fn tell_apart(speakers: &mut [String]) {
    let mut taken = std::collections::HashSet::new();
    for (place, name) in speakers.iter_mut().enumerate() {
        while !taken.insert(name.to_lowercase()) {
            *name = format!("{name}-{}", place + 1);
        }
    }
}

// The phonemes of each cluster together, from the longest, which Piper prefers. One without its own
// identifiers is left out, so its vowels are said one by one instead of being lost.
fn join_clusters(
    clusters: &[Vec<String>],
    ids: &BTreeMap<String, Vec<i64>>,
) -> Result<Vec<String>, ErrorConfigurationPiper> {
    if clusters.len() > MAX_CLUSTERS {
        return Err(ErrorConfigurationPiper::UnsupportedSchema);
    }
    let mut joined: Vec<_> = clusters.iter().map(|parts| parts.concat()).collect();
    joined.retain(|cluster| cluster.chars().nth(1).is_some() && ids.contains_key(cluster));
    joined.sort_by_key(|cluster| std::cmp::Reverse(cluster.chars().count()));
    Ok(joined)
}

fn validate_table(
    ids: &BTreeMap<String, Vec<i64>>,
    amount_symbols: i64,
) -> Result<(), ErrorConfigurationPiper> {
    if !(3..=MAX_SYMBOLS_DECLARED).contains(&amount_symbols) {
        return Err(ErrorConfigurationPiper::AmountSymbolsInvalidates);
    }
    let range_extent = 0..amount_symbols;
    if ids.values().flatten().any(|id| !range_extent.contains(id)) {
        return Err(ErrorConfigurationPiper::IdsOutsideOfRange);
    }
    for (symbol, id) in [("^", START_PIPER), ("$", END_PIPER), ("_", PADDING_PIPER)] {
        if ids.get(symbol).map(Vec::as_slice) != Some([id].as_slice()) {
            return Err(ErrorConfigurationPiper::MarkersInvalid);
        }
    }
    Ok(())
}

#[cfg(test)]
mod vowel_clusters {
    use std::collections::BTreeMap;

    // A cluster that the voice has no identifier for does not take its vowels with it.
    #[test]
    fn a_cluster_without_identifiers_is_left_out() {
        let ids: BTreeMap<_, _> = [("a", 3), ("i", 4), ("s", 5), ("au", 6)]
            .into_iter()
            .map(|(symbol, id)| (symbol.to_owned(), vec![id]))
            .collect();
        let cluster = |parts: [&str; 2]| parts.map(str::to_owned).to_vec();
        let joined = super::join_clusters(&[cluster(["a", "i"]), cluster(["a", "u"])], &ids);
        assert_eq!(joined.ok(), Some(vec!["au".to_owned()]));
    }
}

#[cfg(test)]
mod trial_sounds {
    use std::collections::BTreeMap;

    // A voice without the latin a is tried with another sound of its table.
    #[test]
    fn a_voice_is_tried_with_a_sound_that_it_has() {
        for (symbols, expected) in [
            (vec!["_", "a", "ɑ"], Some("a")),
            (vec!["_", "b", "ɑ", "ə"], Some("ɑ")),
            (vec!["^", "_", "!", "ʃ"], Some("ʃ")),
            (vec!["^", "$", "_"], None),
        ] {
            let ids: BTreeMap<_, _> = symbols
                .into_iter()
                .map(|symbol| (symbol.to_owned(), vec![3]))
                .collect();
            assert_eq!(super::choose_trial_sound(&ids), expected);
        }
    }
}

#[cfg(test)]
mod speaker_names {
    use std::collections::BTreeMap;

    // Two speakers never share a name, so each one can be asked for.
    #[test]
    fn repeated_names_keep_their_speakers() {
        for (names, expected) in [
            (vec![("2", 0)], ["2", "2-2"]),
            (vec![("Ana", 0), ("ANA", 1)], ["Ana", "ANA-2"]),
        ] {
            let names: BTreeMap<_, _> = names
                .into_iter()
                .map(|(name, number)| (name.to_owned(), number))
                .collect();
            let speakers = super::order_speakers(2, names);
            assert_eq!(speakers.ok(), Some(expected.map(str::to_owned).to_vec()));
        }
    }
}
