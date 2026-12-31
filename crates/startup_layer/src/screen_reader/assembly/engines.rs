//! building the speech engine: classic eSpeak or Daniela with Piper (decision 0072).
//!
//! Daniela is only mounted if the configuration asks for it; if its files are not there, the reader
//! falls back to eSpeak and the assembly reports it so that the greeting says so. this runs at
//! startup, off the fast path.

use std::error::Error;
use std::path::PathBuf;
use std::time::Duration;

use domain::{DanielaDuration, DanielaSpeed, ReaderVoice, SpeechRate};
use ffi_espeak::{InitialVoice, PreparationEspeak, SettingEspeak};
use infrastructure_speech::engine_reader::combine_engines;
use infrastructure_speech::piper::{ConfigurationPiper, MAX_BYTES_JSON};
use infrastructure_speech::piper_engine::PolicyMemoryOrt;
use infrastructure_speech::{
    CardVoice, ConfigurationEspeak, EngineReader, Espeak, ModelsDaniela, PartsModel, Piper,
    can_shorten_daniela,
};

use messages::language::SessionLanguage;
use messages::screen_reader::MissingVoice;

use super::super::configuration::ReaderConfig;
use super::ErrorSpeakFocus;
use super::accelerator::accelerator;
use crate::voice_places;
use installed::{models_installed, mount_installed, mount_rhvoice};

mod installed;

/// the engine the configuration requested (decision 0072). eSpeak claims its global cycle and
/// starts its thread; Daniela loads ONNX and its voice, and if it cannot, the reader falls back to
/// eSpeak with a notice. the frequency the engine reports must be valid.
pub(super) fn mount_engine(
    config: &ReaderConfig,
    language: SessionLanguage,
) -> Result<(EngineReader, Option<MissingVoice>), Box<dyn Error>> {
    let voice = config.speech_effective();
    let preparation = prepare_espeak(config, initial_voice(voice, language))?;
    match voice {
        ReaderVoice::Espeak => Ok((
            EngineReader::Espeak(mount_espeak_configured(preparation, config)?),
            None,
        )),
        ReaderVoice::Daniela => mount_daniela(preparation, config, language),
        ReaderVoice::Mixed => mount_mixed(preparation, config, language),
        ReaderVoice::Rhvoice => mount_rhvoice(preparation, config, language, None),
        ReaderVoice::Installed(name) => mount_installed(preparation, config, language, name),
    }
}

fn mount_espeak_configured(
    preparation: PreparationEspeak,
    config: &ReaderConfig,
) -> Result<Espeak, Box<dyn Error>> {
    let mut engine = mount_espeak(preparation, config)?;
    if config.voice != ReaderVoice::Espeak {
        let speed = speed_espeak(config.speed_daniela);
        engine.adjust(SettingEspeak::speed(speed)?)?;
    }
    Ok(engine)
}

// Without the chosen voice nobody needs its phonemes, so eSpeak speaks the language of the session.
fn mount_backup(
    mut preparation: PreparationEspeak,
    config: &ReaderConfig,
    language: SessionLanguage,
    missing: MissingVoice,
) -> Result<(EngineReader, Option<MissingVoice>), Box<dyn Error>> {
    // without that language, the one that it already has is better than silence
    let _ = preparation.speak_in(initial_voice(ReaderVoice::Espeak, language));
    let espeak = mount_espeak(preparation, config)?;
    Ok((EngineReader::Espeak(espeak), Some(missing)))
}

fn mount_mixed(
    preparation: PreparationEspeak,
    config: &ReaderConfig,
    language: SessionLanguage,
) -> Result<(EngineReader, Option<MissingVoice>), Box<dyn Error>> {
    let models = find_daniela(config);
    let Ok(piper) = Piper::create_for_ipa_with_policy(models, policy(config)) else {
        return mount_backup(preparation, config, language, MissingVoice::Daniela);
    };
    let espeak = mount_espeak(preparation, config)?;
    let frequency = piper.frequency();
    let navigation = mount_navigation(config).filter(|voice| voice.frequency() == frequency);
    let navigation_missing = config.navigation_voice.is_some() && navigation.is_none();
    let engine = combine_engines(espeak, piper, navigation);
    let backup = if matches!(engine, EngineReader::Espeak(_)) {
        Some(MissingVoice::Daniela)
    } else {
        navigation_missing.then_some(MissingVoice::Navigation)
    };
    Ok((engine, backup))
}

/// The Piper voice of navigation, if the configuration asks for one and it loads.
fn mount_navigation(config: &ReaderConfig) -> Option<Piper> {
    let voice = PathBuf::from(config.navigation_voice.as_ref()?.as_text());
    let name = voice.file_name()?.to_str()?.to_owned();
    let card = voice.join(format!("{name}.onnx.json"));
    let card = ffi_linux::read_regular(&card, MAX_BYTES_JSON as u64).ok()?;
    if !shares_phonemes(&card) {
        return None;
    }
    let models = ModelsDaniela {
        json: CardVoice::Contents(card),
        parts: PartsModel::Split {
            encoder: voice.join(format!("transmision/{name}.encoder.onnx")),
            decoder: voice.join(format!("transmision/{name}.decoder.onnx")),
        },
        accelerator: None,
        ..models_daniela(config)
    };
    Piper::create_for_ipa_with_policy(models, policy(config)).ok()
}

// Whether a voice understands the phonemes of Daniela: eSpeak gives both the same ones, in Spanish.
fn shares_phonemes(card: &[u8]) -> bool {
    ConfigurationPiper::from_json(card).is_ok_and(|voice| {
        let language = voice.speech_espeak().split(['-', '_']).next();
        language.is_some_and(|language| language.eq_ignore_ascii_case("es"))
    })
}

fn mount_daniela(
    preparation: PreparationEspeak,
    config: &ReaderConfig,
    language: SessionLanguage,
) -> Result<(EngineReader, Option<MissingVoice>), Box<dyn Error>> {
    let bundle = config
        .package_daniela
        .as_ref()
        .map(|file_path| PathBuf::from(file_path.as_text()));
    let models = find_daniela(config);
    match Piper::create_with_policy_and_package(preparation, models, bundle, policy(config)) {
        Ok(engine) => Ok((EngineReader::Daniela(engine), None)),
        Err((_, backup)) => mount_backup(*backup, config, language, MissingVoice::Daniela),
    }
}

// Daniela needs Spanish phonemes in both standalone and mixed mode.
const fn initial_voice(voice: ReaderVoice, language: SessionLanguage) -> InitialVoice {
    match (voice, language) {
        (ReaderVoice::Espeak | ReaderVoice::Rhvoice, SessionLanguage::English) => {
            InitialVoice::English
        }
        _ => InitialVoice::Spanish,
    }
}

/// the eSpeak preparation with the requested slice; both engines use it.
fn prepare_espeak(
    config: &ReaderConfig,
    voice: InitialVoice,
) -> Result<PreparationEspeak, Box<dyn Error>> {
    let audio_chunk =
        u32::try_from(config.chunk_espeak_ms).unwrap_or(PreparationEspeak::CHUNK_MS_PER_OMISSION);
    Ok(PreparationEspeak::with_initial_voice(audio_chunk, voice)?)
}

/// the eSpeak engine with the reader's trimming, pauses and speed.
fn mount_espeak(
    preparation: PreparationEspeak,
    config: &ReaderConfig,
) -> Result<Espeak, Box<dyn Error>> {
    let mut engine = Espeak::make(preparation, configuration_blocks(config))?;
    if engine.frequency() == 0 {
        return Err(ErrorSpeakFocus::FrequencyInvalidates.into());
    }
    if config.speech_rate != SpeechRate::default() {
        let speed = i32::from(config.speech_rate.words_per_minute());
        engine.adjust(SettingEspeak::speed(speed)?)?;
    }
    Ok(engine)
}

fn configuration_blocks(config: &ReaderConfig) -> ConfigurationEspeak {
    ConfigurationEspeak {
        trim_silence_initial: !config.without_trim,
        trim_silence_final: !config.without_trim_final,
        pause_final: Duration::from_millis(config.pause_final_ms),
        pause_maximum: config.pause_maximum_ms.map(Duration::from_millis),
        // At startup each application that does not answer holds the loop for five seconds, and the
        // greeting has to be heard after them.
        timeout_without_consumer: Duration::from_secs(60),
        ..ConfigurationEspeak::default()
    }
}

/// Daniela where her package leaves her, or in the folder of the user as Piper publishes her.
fn find_daniela(config: &ReaderConfig) -> ModelsDaniela {
    let models = models_daniela(config);
    if is_whole(&models) || config.voices.is_some() {
        return models;
    }
    let shelf = voice_places::shelf();
    let voice = shelf
        .voice("daniela")
        .and_then(|voice| voice.source.as_ref().ok());
    voice
        .and_then(|source| models_installed(config, source))
        .filter(|(models, _)| speaks_her_phonemes(models))
        // she speaks with the device that was chosen for her, wherever her files are
        .map_or(models, |(found, _)| ModelsDaniela {
            accelerator: accelerator(config.daniela_device),
            ..found
        })
}

// Whether the card of a copy asks for the phonemes that Daniela is given. Somebody may have replaced it.
fn speaks_her_phonemes(models: &ModelsDaniela) -> bool {
    matches!(&models.json, CardVoice::Contents(card) if shares_phonemes(card))
}

// A file that somebody left alone, or a card that cannot be read, does not hide another copy of the
// voice.
fn is_whole(models: &ModelsDaniela) -> bool {
    let CardVoice::Path(card) = &models.json else {
        return false;
    };
    let has_card = ffi_linux::read_regular(card, MAX_BYTES_JSON as u64)
        .is_ok_and(|card| ConfigurationPiper::from_json(&card).is_ok());
    let PartsModel::Split { encoder, decoder } = &models.parts else {
        return false;
    };
    has_card && encoder.is_file() && decoder.is_file()
}

/// The ONNX library and the voice that the configuration requests.
fn models_daniela(config: &ReaderConfig) -> ModelsDaniela {
    let library = config.onnxruntime.as_ref().map_or_else(
        || voice_places::home_path(".local/lib/blindtext/libonnxruntime.so"),
        |file_path| PathBuf::from(file_path.as_text()),
    );
    let voice = config.voices.as_ref().map_or_else(
        || voice_places::package_folder().join("es_AR-daniela-high"),
        |file_path| PathBuf::from(file_path.as_text()),
    );
    let (speed, duration) = pace_daniela(config);
    ModelsDaniela {
        library,
        json: voice.join("es_AR-daniela-high.onnx.json").into(),
        parts: PartsModel::Split {
            encoder: voice.join("transmision/es_AR-daniela-high.encoder.onnx"),
            decoder: voice.join("transmision/es_AR-daniela-high.decoder.onnx"),
        },
        threads: config.threads_daniela,
        tone: config.tone_daniela,
        speed,
        duration,
        accelerator: accelerator(config.daniela_device),
    }
}

// Above her own speed her audio is shortened too, unless her own options ask for something else.
fn pace_daniela(config: &ReaderConfig) -> (DanielaSpeed, DanielaDuration) {
    let own = (config.speed_daniela, config.daniela_duration);
    let usual = DanielaDuration::default();
    let shared = config.speech_rate.for_daniela();
    if !config.daniela_own_pace && shared.1 != usual && can_shorten_daniela() {
        shared
    } else {
        own
    }
}

fn policy(config: &ReaderConfig) -> PolicyMemoryOrt {
    if config.block_weights_daniela {
        PolicyMemoryOrt::Blocked
    } else {
        PolicyMemoryOrt::Normal
    }
}

fn speed_espeak(speed: DanielaSpeed) -> i32 {
    let percentage = i32::from(speed.percentage());
    ((175 * percentage + 50) / 100).clamp(80, 450)
}

#[cfg(test)]
mod tests_threshold {
    use super::{
        CardVoice, DanielaDuration, DanielaSpeed, InitialVoice, PartsModel, ReaderConfig,
        ReaderVoice, SessionLanguage, SpeechRate, initial_voice, is_whole, models_daniela,
        pace_daniela, shares_phonemes, speed_espeak,
    };

    #[test]
    fn session_language_preserves_the_spanish_phonemizer_for_daniela() {
        for (voice, english) in [
            (ReaderVoice::Espeak, InitialVoice::English),
            (ReaderVoice::Rhvoice, InitialVoice::English),
            (ReaderVoice::Daniela, InitialVoice::Spanish),
            (ReaderVoice::Mixed, InitialVoice::Spanish),
        ] {
            assert_eq!(
                initial_voice(voice, SessionLanguage::Spanish),
                InitialVoice::Spanish
            );
            assert_eq!(initial_voice(voice, SessionLanguage::English), english);
        }
    }

    // The options of Daniela win over the speed of the reader, and her own speed needs no help.
    #[test]
    fn the_options_of_daniela_win_over_the_speed_of_the_reader() {
        let rate = SpeechRate::new(375).unwrap();
        let mut config = ReaderConfig {
            speech_rate: rate,
            speed_daniela: DanielaSpeed::new(120).unwrap(),
            daniela_own_pace: true,
            ..ReaderConfig::default()
        };
        let own = (config.speed_daniela, DanielaDuration::default());
        assert_eq!(pace_daniela(&config), own);
        config.speed_daniela = rate.into();
        config.daniela_duration = DanielaDuration::new(80).unwrap();
        let own = (config.speed_daniela, config.daniela_duration);
        assert_eq!(pace_daniela(&config), own);
        // also when what was asked for is what the preference gives
        config.daniela_duration = DanielaDuration::default();
        let own = (config.speed_daniela, config.daniela_duration);
        assert_eq!(pace_daniela(&config), own);
        let usual = (DanielaSpeed::default(), DanielaDuration::default());
        assert_eq!(pace_daniela(&ReaderConfig::default()), usual);
    }

    // Only the three files together are a voice.
    #[test]
    fn a_file_alone_is_not_a_voice() {
        let folder = tempfile::tempdir().unwrap();
        let [card, encoder, decoder] =
            ["card", "encoder", "decoder"].map(|it| folder.path().join(it));
        let mut models = models_daniela(&ReaderConfig::default());
        models.json = CardVoice::Path(card.clone());
        models.parts = PartsModel::Split {
            encoder: encoder.clone(),
            decoder: decoder.clone(),
        };
        let right = r#"{"audio":{"sample_rate":22050},"espeak":{"voice":"es"},"num_symbols":256,
            "num_speakers":1,"phoneme_id_map":{"_":[0],"^":[1],"$":[2]}}"#;
        for (file, text, whole) in [
            (&encoder, "x", false),
            (&decoder, "x", false),
            (&card, "", false),
            (&card, "x", false),
            (&card, right, true),
        ] {
            std::fs::write(file, text).unwrap();
            assert_eq!(is_whole(&models), whole);
        }
    }

    // A voice of another language would say the Spanish phonemes as other words.
    #[test]
    fn a_voice_of_navigation_speaks_the_language_of_daniela() {
        for (language, shares) in [
            ("es-419", true),
            ("es", true),
            ("en-us", false),
            ("et", false),
        ] {
            let card = format!(
                r#"{{"audio":{{"sample_rate":22050}},"espeak":{{"voice":"{language}"}},
                "num_symbols":256,"num_speakers":1,
                "phoneme_id_map":{{"_":[0],"^":[1],"$":[2]}}}}"#
            );
            assert_eq!(shares_phonemes(card.as_bytes()), shares, "{language}");
        }
        assert!(!shares_phonemes(b"{}"));
    }

    #[test]
    fn converts_rounds_and_clamps_rate() {
        for (percentage, anticipated) in [(50, 88), (100, 175), (101, 177), (257, 450), (300, 450)]
        {
            assert_eq!(
                speed_espeak(DanielaSpeed::new(percentage).unwrap()),
                anticipated
            );
        }
    }
}
