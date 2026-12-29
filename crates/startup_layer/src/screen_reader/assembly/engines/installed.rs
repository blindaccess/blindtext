//! The voices that the user added, and the ones of `RHVoice`.

use std::error::Error;

use application_layer::voice_choice::{ShelfVoice, VoiceShelf, VoiceSource};
use domain::VoiceName;
use ffi_espeak::{InitialVoice, LabelEspeak, PreparationEspeak};
use infrastructure_speech::piper::{ConfigurationPiper, MAX_BYTES_JSON};
use infrastructure_speech::{
    CardVoice, EngineReader, ModelsDaniela, PartsModel, Piper, Rhvoice, RhvoiceVoice,
};
use messages::language::SessionLanguage;
use messages::screen_reader::MissingVoice;

use super::super::super::configuration::ReaderConfig;
use super::{configuration_blocks, models_daniela, mount_backup, policy};
use crate::voice_places;

/// A voice that the user added. Without it eSpeak speaks, and the greeting says so.
pub(super) fn mount_installed(
    mut preparation: PreparationEspeak,
    config: &ReaderConfig,
    language: SessionLanguage,
    name: VoiceName,
) -> Result<(EngineReader, Option<MissingVoice>), Box<dyn Error>> {
    let shelf = voice_places::shelf();
    let found = shelf.voice(name.as_text());
    let source = found.and_then(|voice| voice.source.as_ref().ok());
    if source == Some(&VoiceSource::Rhvoice) {
        let chosen = Some((&shelf, own_name(found, name)));
        return mount_rhvoice(preparation, config, language, chosen);
    }
    let backup = match source.and_then(|source| models_installed(config, source)) {
        // with the phonemes of another language the voice would say other words
        Some((models, spoken)) if preparation.speak_in(spoken) => {
            match Piper::create_with_policy_and_package(preparation, models, None, policy(config)) {
                Ok(engine) => return Ok((EngineReader::Daniela(engine), None)),
                Err((_, backup)) => *backup,
            }
        }
        _ => preparation,
    };
    let shown = MissingVoice::Installed(own_name(found, name));
    mount_backup(backup, config, language, shown)
}

// The name that the voice has now: `RHVoice` only knows its voices with their own capitals, and the
// preference has the whole name of a file, which is long to hear.
fn own_name(found: Option<&ShelfVoice>, name: VoiceName) -> VoiceName {
    found
        .and_then(|voice| VoiceName::new(&voice.name))
        .unwrap_or(name)
}

/// The files of a voice of Piper and the language of eSpeak that gives its phonemes.
pub(super) fn models_installed(
    config: &ReaderConfig,
    source: &VoiceSource,
) -> Option<(ModelsDaniela, InitialVoice)> {
    let (VoiceSource::Piper { json, .. } | VoiceSource::PiperSplit { json, .. }) = source else {
        return None;
    };
    let bytes = ffi_linux::read_regular(json, MAX_BYTES_JSON as u64).ok()?;
    let voice = ConfigurationPiper::from_json(&bytes).ok()?;
    let parts = parts_of(source, &voice)?;
    let spoken = LabelEspeak::new(voice.speech_espeak())?;
    let models = ModelsDaniela {
        // the same card gives the language and the numbers, also if somebody replaces it now
        json: CardVoice::Contents(bytes),
        parts,
        accelerator: None,
        ..models_daniela(config)
    };
    Some((models, InitialVoice::Of(spoken)))
}

// The graphs of a voice. The card may be another one since the voices were listed, and if now it has
// several speakers, nobody has chosen one of them.
fn parts_of(source: &VoiceSource, voice: &ConfigurationPiper) -> Option<PartsModel> {
    let has_several = voice.speakers().len() > 1;
    match source.clone() {
        VoiceSource::Piper {
            model,
            speaker: Some(speaker),
            ..
        } => {
            let speaker = Some(number_of(voice, &speaker.name)?);
            Some(PartsModel::Whole { model, speaker })
        }
        _ if has_several => None,
        VoiceSource::Piper { model, .. } => {
            let speaker = None;
            Some(PartsModel::Whole { model, speaker })
        }
        VoiceSource::PiperSplit {
            encoder, decoder, ..
        } => Some(PartsModel::Split { encoder, decoder }),
        VoiceSource::Rhvoice => None,
    }
}

// The number that a card gives now to one of its speakers.
fn number_of(voice: &ConfigurationPiper, speaker: &str) -> Option<i64> {
    let place = voice.speakers().iter().position(|name| name == speaker)?;
    i64::try_from(place).ok()
}

/// The voice of this name, or the usual one of `RHVoice` without a name.
pub(super) fn mount_rhvoice(
    preparation: PreparationEspeak,
    config: &ReaderConfig,
    language: SessionLanguage,
    chosen: Option<(&VoiceShelf, VoiceName)>,
) -> Result<(EngineReader, Option<MissingVoice>), Box<dyn Error>> {
    let resources = match chosen {
        Some((shelf, _)) => shelf.rhvoice().resources.clone(),
        None => voice_places::shelf().rhvoice().resources.clone(),
    };
    let voice = RhvoiceVoice {
        libraries: Some(voice_places::home_path(".local/lib/blindtext")),
        data: voice_places::rhvoice_data(),
        resources,
        name: chosen.map(|(_, name)| name.as_text().to_owned()),
    };
    if let Ok(engine) = Rhvoice::make(voice, config.speech_rate, configuration_blocks(config)) {
        return Ok((EngineReader::Rhvoice(engine), None));
    }
    let missing = chosen.map_or(MissingVoice::Rhvoice, |(_, name)| {
        MissingVoice::Installed(name)
    });
    mount_backup(preparation, config, language, missing)
}

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]

    use infrastructure_speech::voice_folder::look_for_voices;

    use super::*;

    // A card that somebody replaces after the voices were listed gives another number to each name.
    #[test]
    fn a_speaker_is_found_by_its_name() {
        let folder = tempfile::tempdir().unwrap();
        let base = folder.path().join("es_ES-duo-medium");
        let card = |ana: u8, luis: u8| {
            let text = format!(
                r#"{{"audio":{{"sample_rate":22050}},"espeak":{{"voice":"es"}},"num_symbols":256,
                "num_speakers":2,"speaker_id_map":{{"Ana":{ana},"Luis":{luis}}},
                "phoneme_id_map":{{"_":[0],"^":[1],"$":[2]}}}}"#
            );
            std::fs::write(base.with_extension("onnx.json"), text).unwrap();
        };
        card(0, 1);
        std::fs::write(base.with_extension("onnx"), "x").unwrap();
        let shelf = look_for_voices(&[folder.path().to_owned()], None);
        let source = shelf.voice("duo Ana").unwrap().source.clone().unwrap();
        for (ana, luis) in [(0, 1), (1, 0)] {
            card(ana, luis);
            let (models, _) = models_installed(&ReaderConfig::default(), &source).unwrap();
            let PartsModel::Whole { speaker, .. } = models.parts else {
                panic!("a voice of one file");
            };
            assert_eq!(speaker, Some(i64::from(ana)));
        }
    }

    // The preferences file may have the name with any capitals.
    #[test]
    fn rhvoice_receives_the_name_of_its_card() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join("mateo")).unwrap();
        let card = folder.path().join("mateo/voice.info");
        std::fs::write(card, "name=Mateo\nlanguage=Spanish\n").unwrap();
        let shelf = look_for_voices(&[folder.path().to_owned()], None);
        for written in ["Mateo", "mateo", "MATEO"] {
            let name = VoiceName::new(written).unwrap();
            let own = own_name(shelf.voice(written), name);
            assert_eq!(own.as_text(), "Mateo");
        }
        let gone = VoiceName::new("gone").unwrap();
        assert_eq!(own_name(shelf.voice("gone"), gone), gone);
    }
}
