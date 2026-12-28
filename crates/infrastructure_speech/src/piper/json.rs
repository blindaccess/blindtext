//! Private JSON schema of the Piper configuration.

use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;

use serde::Deserialize;
use serde::de::{Deserializer, Error, MapAccess, Visitor, value::MapAccessDeserializer};

use super::{ErrorConfigurationPiper, MAX_ENTRIES_TABLE, MAX_IDS_PER_SYMBOL, MAX_SCALARS_SYMBOL};

// Older Piper exports wrote the name of the Python enum member.
const ESPEAK_PHONEME_TYPES: [&str; 2] = ["espeak", "PhonemeType.ESPEAK"];

#[derive(Deserialize)]
pub(super) struct ConfigurationJson {
    #[serde(deserialize_with = "only_object")]
    pub(super) audio: AudioJson,
    #[serde(deserialize_with = "only_object")]
    pub(super) espeak: EspeakJson,
    #[serde(rename = "inference", default, deserialize_with = "only_object")]
    pub(super) inference: InferenceJson,
    #[serde(rename = "phoneme_type", default = "type_default")]
    type_phoneme: String,
    #[serde(rename = "num_speakers")]
    pub(super) amount_hablantes: u32,
    #[serde(rename = "num_symbols")]
    pub(super) amount_symbols: i64,
    #[serde(rename = "phoneme_map", default)]
    conversion_phonemes: BTreeMap<String, serde_json::Value>,
    #[serde(rename = "speaker_id_map", default)]
    pub(super) hablantes: BTreeMap<String, i64>,
    #[serde(rename = "default_speaker_id", default)]
    speaker_default: u32,
    #[serde(rename = "vowel_clusters")]
    pub(super) combinations_vowels: Option<Vec<Vec<String>>>,
    #[serde(rename = "phoneme_id_map", deserialize_with = "table_ids")]
    pub(super) ids: BTreeMap<String, Vec<i64>>,
}

impl ConfigurationJson {
    pub(super) fn validate_schema(&self) -> Result<(), ErrorConfigurationPiper> {
        if !ESPEAK_PHONEME_TYPES.contains(&self.type_phoneme.as_str())
            || self.speaker_default >= self.amount_hablantes
            || !self.conversion_phonemes.is_empty()
        {
            return Err(ErrorConfigurationPiper::SchemaNoSoportado);
        }
        Ok(())
    }
}

#[derive(Deserialize)]
pub(super) struct AudioJson {
    #[serde(rename = "sample_rate")]
    pub(super) frequency_hz: u32,
}

#[derive(Deserialize)]
pub(super) struct EspeakJson {
    #[serde(rename = "voice")]
    pub(super) voice: String,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(default)]
pub(super) struct InferenceJson {
    #[serde(rename = "noise_scale")]
    pub(super) noise_generator: f64,
    #[serde(rename = "length_scale")]
    pub(super) duration: f64,
    #[serde(rename = "noise_w")]
    pub(super) noise_duration: f64,
}

impl Default for InferenceJson {
    fn default() -> Self {
        Self {
            noise_generator: 0.667,
            duration: 1.0,
            noise_duration: 0.8,
        }
    }
}

fn type_default() -> String {
    "espeak".to_owned()
}

pub(super) fn read_from(spoken_text: &str) -> serde_json::Result<ConfigurationJson> {
    let mut deserializer_state = serde_json::Deserializer::from_str(spoken_text);
    let configuration = only_object(&mut deserializer_state)?;
    deserializer_state.end()?;
    Ok(configuration)
}

/// Requires an object even for types where serde also accepts sequences.
fn only_object<'a, D, T>(deserializer_state: D) -> Result<T, D::Error>
where
    D: Deserializer<'a>,
    T: Deserialize<'a>,
{
    deserializer_state.deserialize_map(VisitorObject(PhantomData))
}

struct VisitorObject<T>(PhantomData<T>);

impl<'a, T: Deserialize<'a>> Visitor<'a> for VisitorObject<T> {
    type Value = T;

    fn expecting(&self, value_format: &mut fmt::Formatter<'_>) -> fmt::Result {
        value_format.write_str("objeto de configuración Piper")
    }

    fn visit_map<M: MapAccess<'a>>(self, mapping: M) -> Result<T, M::Error> {
        T::deserialize(MapAccessDeserializer::new(mapping))
    }
}

fn table_ids<'a, D>(deserializer_state: D) -> Result<BTreeMap<String, Vec<i64>>, D::Error>
where
    D: Deserializer<'a>,
{
    deserializer_state.deserialize_map(VisitorTable)
}

struct VisitorTable;

impl<'a> Visitor<'a> for VisitorTable {
    type Value = BTreeMap<String, Vec<i64>>;

    fn expecting(&self, value_format: &mut fmt::Formatter<'_>) -> fmt::Result {
        value_format.write_str("objeto de símbolos e IDs de Piper")
    }

    fn visit_map<M: MapAccess<'a>>(self, mut mapping: M) -> Result<Self::Value, M::Error> {
        let mut ids = BTreeMap::new();
        while let Some((symbol, sequence_chain)) = mapping.next_entry::<String, Vec<i64>>()? {
            if ids.len() == MAX_ENTRIES_TABLE {
                return Err(M::Error::custom("voz.piper.limite_tabla"));
            }
            if !(1..=MAX_SCALARS_SYMBOL).contains(&symbol.chars().count()) {
                return Err(M::Error::custom("voz.piper.simbolo_invalido"));
            }
            if sequence_chain.is_empty() || sequence_chain.len() > MAX_IDS_PER_SYMBOL {
                return Err(M::Error::custom("voz.piper.cantidad_ids_invalida"));
            }
            if ids.insert(symbol, sequence_chain).is_some() {
                return Err(M::Error::custom("voz.piper.simbolo_duplicado"));
            }
        }
        Ok(ids)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::super::{ConfigurationPiper, ErrorConfigurationPiper};

    // Build the smallest voice file that declares the given phoneme type.
    fn voice_with(phoneme_type: &str) -> String {
        format!(
            r#"{{"audio":{{"sample_rate":22050}},"espeak":{{"voice":"es-419"}},
            "num_symbols":256,"num_speakers":1,"phoneme_type":"{phoneme_type}",
            "phoneme_id_map":{{"_":[0],"^":[1],"$":[2]," ":[3],"a":[14]}}}}"#
        )
    }

    #[test]
    fn accepts_both_names_of_the_espeak_phonemes() {
        for phoneme_type in ["espeak", "PhonemeType.ESPEAK"] {
            ConfigurationPiper::desde_json(voice_with(phoneme_type).as_bytes()).unwrap();
        }
    }

    #[test]
    fn rejects_other_phoneme_types() {
        for phoneme_type in ["text", "PhonemeType.TEXT", "PhonemeType.PINYIN", ""] {
            assert!(matches!(
                ConfigurationPiper::desde_json(voice_with(phoneme_type).as_bytes()),
                Err(ErrorConfigurationPiper::SchemaNoSoportado)
            ));
        }
    }
}
