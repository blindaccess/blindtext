//! building the speech engine: classic eSpeak or Daniela with Piper (decision 0072).
//!
//! Daniela is only mounted if the configuration asks for it; if its files are not there, the reader
//! falls back to eSpeak and the assembly reports it so that the greeting says so. this runs at
//! startup, off the fast path.

use std::error::Error;
use std::path::PathBuf;
use std::time::Duration;

use domain::{DanielaDuration, DanielaSpeed, ReaderVoice, SpeechRate, VoiceName};
use ffi_espeak::{InitialVoice, LabelEspeak, PreparationEspeak, SettingEspeak};
use infrastructure_speech::engine_reader::combine_engines;
use infrastructure_speech::piper::{ConfigurationPiper, MAX_BYTES_JSON};
use infrastructure_speech::piper_engine::PolicyMemoryOrt;
use infrastructure_speech::voice_folder::{VoiceShelf, VoiceSource};
use infrastructure_speech::{
    ConfigurationEspeak, EngineReader, Espeak, ModelsDaniela, PartsModel, Piper, Rhvoice,
    RhvoiceVoice, can_shorten_daniela,
};

use messages::language::SessionLanguage;
use messages::screen_reader::MissingVoice;

use super::super::configuration::ReaderConfig;
use super::ErrorSpeakFocus;
use super::accelerator::accelerator;
use crate::voices;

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
        ReaderVoice::Rhvoice => mount_rhvoice(preparation, config, None),
        ReaderVoice::Installed(name) => mount_installed(preparation, config, language, name),
    }
}

/// A voice that the user added. Without it eSpeak speaks, and the greeting says so.
fn mount_installed(
    mut preparation: PreparationEspeak,
    config: &ReaderConfig,
    language: SessionLanguage,
    name: VoiceName,
) -> Result<(EngineReader, Option<MissingVoice>), Box<dyn Error>> {
    let shelf = voices::shelf();
    let source = shelf
        .voice(name.as_text())
        .and_then(|voice| voice.source.as_ref().ok());
    let models = match source {
        Some(VoiceSource::Rhvoice) => {
            return mount_rhvoice(preparation, config, Some((&shelf, name)));
        }
        Some(source) => models_installed(config, source),
        None => None,
    };
    let backup = match models {
        Some((models, spoken)) => {
            preparation.speak_in(spoken);
            match Piper::create_with_policy_and_package(preparation, models, None, policy(config)) {
                Ok(engine) => return Ok((EngineReader::Daniela(engine), None)),
                Err((_, backup)) => *backup,
            }
        }
        None => preparation,
    };
    let (engine, _) = mount_without_daniela(backup, config, language)?;
    Ok((engine, Some(MissingVoice::Installed(name))))
}

/// The files of a voice of Piper and the language of eSpeak that gives its phonemes.
fn models_installed(
    config: &ReaderConfig,
    source: &VoiceSource,
) -> Option<(ModelsDaniela, InitialVoice)> {
    let (json, parts) = match source.clone() {
        VoiceSource::Piper {
            json,
            model,
            speaker,
        } => (json, PartsModel::Whole { model, speaker }),
        VoiceSource::PiperSplit {
            json,
            encoder,
            decoder,
        } => (json, PartsModel::Split { encoder, decoder }),
        VoiceSource::Rhvoice => return None,
    };
    let bytes = ffi_linux::read_regular(&json, MAX_BYTES_JSON as u64).ok()?;
    let voice = ConfigurationPiper::desde_json(&bytes).ok()?;
    let spoken = LabelEspeak::new(voice.speech_espeak())?;
    let models = ModelsDaniela {
        json,
        parts,
        accelerator: None,
        ..models_daniela(config)
    };
    Some((models, InitialVoice::Of(spoken)))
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

/// The voice of this name, or the usual one of `RHVoice` without a name.
fn mount_rhvoice(
    preparation: PreparationEspeak,
    config: &ReaderConfig,
    chosen: Option<(&VoiceShelf, VoiceName)>,
) -> Result<(EngineReader, Option<MissingVoice>), Box<dyn Error>> {
    let resources = match chosen {
        Some((shelf, _)) => shelf.rhvoice().resources.clone(),
        None => voices::shelf().rhvoice().resources.clone(),
    };
    let voice = RhvoiceVoice {
        libraries: Some(voices::home_path(".local/lib/blindtext")),
        data: voices::rhvoice_data(),
        resources,
        name: chosen.map(|(_, name)| name.as_text().to_owned()),
    };
    match Rhvoice::make(voice, config.speech_rate, configuration_blocks(config)) {
        Ok(engine) => Ok((EngineReader::Rhvoice(engine), None)),
        Err(_) => Ok((
            EngineReader::Espeak(mount_espeak(preparation, config)?),
            Some(chosen.map_or(MissingVoice::Rhvoice, |(_, name)| {
                MissingVoice::Installed(name)
            })),
        )),
    }
}

// Without Daniela nobody needs Spanish phonemes, so eSpeak speaks the language of the session.
fn mount_without_daniela(
    mut preparation: PreparationEspeak,
    config: &ReaderConfig,
    language: SessionLanguage,
) -> Result<(EngineReader, Option<MissingVoice>), Box<dyn Error>> {
    preparation.speak_in(initial_voice(ReaderVoice::Espeak, language));
    let espeak = mount_espeak(preparation, config)?;
    Ok((EngineReader::Espeak(espeak), Some(MissingVoice::Daniela)))
}

fn mount_mixed(
    preparation: PreparationEspeak,
    config: &ReaderConfig,
    language: SessionLanguage,
) -> Result<(EngineReader, Option<MissingVoice>), Box<dyn Error>> {
    let models = find_daniela(config);
    let Ok(piper) = Piper::create_for_ipa_with_policy(models, policy(config)) else {
        return mount_without_daniela(preparation, config, language);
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
    let models = ModelsDaniela {
        json: voice.join(format!("{name}.onnx.json")),
        parts: PartsModel::Split {
            encoder: voice.join(format!("transmision/{name}.encoder.onnx")),
            decoder: voice.join(format!("transmision/{name}.decoder.onnx")),
        },
        accelerator: None,
        ..models_daniela(config)
    };
    Piper::create_for_ipa_with_policy(models, policy(config)).ok()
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
        Err((_, backup)) => mount_without_daniela(*backup, config, language),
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
    let is_there = matches!(&models.parts, PartsModel::Split { encoder, .. } if encoder.is_file());
    if is_there || config.voices.is_some() {
        return models;
    }
    let shelf = voices::shelf();
    let voice = shelf
        .voice("daniela")
        .and_then(|voice| voice.source.as_ref().ok());
    voice
        .and_then(|source| models_installed(config, source))
        .map_or(models, |(models, _)| models)
}

/// The ONNX library and the voice that the configuration requests.
fn models_daniela(config: &ReaderConfig) -> ModelsDaniela {
    let library = config.onnxruntime.as_ref().map_or_else(
        || voices::home_path(".local/lib/blindtext/libonnxruntime.so"),
        |file_path| PathBuf::from(file_path.as_text()),
    );
    let voice = config.voices.as_ref().map_or_else(
        || voices::package_folder().join("es_AR-daniela-high"),
        |file_path| PathBuf::from(file_path.as_text()),
    );
    let (speed, duration) = pace_daniela(config);
    ModelsDaniela {
        library,
        json: voice.join("es_AR-daniela-high.onnx.json"),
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
        DanielaDuration, DanielaSpeed, InitialVoice, ReaderConfig, ReaderVoice, SessionLanguage,
        SpeechRate, initial_voice, pace_daniela, speed_espeak,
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
            speed_daniela: DanielaSpeed::new_item(120).unwrap(),
            daniela_own_pace: true,
            ..ReaderConfig::default()
        };
        let own = (config.speed_daniela, DanielaDuration::default());
        assert_eq!(pace_daniela(&config), own);
        config.speed_daniela = rate.into();
        config.daniela_duration = DanielaDuration::new_item(80).unwrap();
        let own = (config.speed_daniela, config.daniela_duration);
        assert_eq!(pace_daniela(&config), own);
        // also when what was asked for is what the preference gives
        config.daniela_duration = DanielaDuration::default();
        let own = (config.speed_daniela, config.daniela_duration);
        assert_eq!(pace_daniela(&config), own);
        let usual = (DanielaSpeed::default(), DanielaDuration::default());
        assert_eq!(pace_daniela(&ReaderConfig::default()), usual);
    }

    #[test]
    fn converts_rounds_and_clamps_rate() {
        for (percentage, anticipated) in [(50, 88), (100, 175), (101, 177), (257, 450), (300, 450)]
        {
            assert_eq!(
                speed_espeak(DanielaSpeed::new_item(percentage).unwrap()),
                anticipated
            );
        }
    }
}
