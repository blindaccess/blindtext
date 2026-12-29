//! The voices that the user added: where they are, which one comes next and what each one lacks.

use std::path::{Path, PathBuf};

use domain::{ReaderVoice, VoiceName};
use infrastructure_speech::voice_folder::{Lack, ShelfVoice, VoiceShelf, look_for_voices};
use messages::language::SessionLanguage;
use messages::voices::{VoiceLack, incomplete, unknown};

/// The folder in plain sight where the user leaves the voices, inside the one of the user.
const PLAIN_FOLDER: &str = "BlindText";
/// The voice that has an engine of its own, and a mix with eSpeak after it.
const DANIELA: &str = "daniela";
/// The data of `RHVoice` that the installer of Mateo names.
const RHVOICE_DATA: &str = "BLINDTEXT_RHVOICE_DATOS";
/// Where the packages of the distributions leave the data of `RHVoice`.
const RHVOICE_SYSTEM: &str = "/usr/share/RHVoice";

/// A path inside the home folder of the user, where the package installs its files.
pub fn home_path(relative: &str) -> PathBuf {
    std::env::var_os("HOME")
        .map_or_else(|| PathBuf::from("/root"), PathBuf::from)
        .join(relative)
}

/// The folder of the voices that the packages install.
pub fn package_folder() -> PathBuf {
    infrastructure_config::data_directory(
        std::env::var_os("XDG_DATA_HOME"),
        std::env::var_os("HOME"),
    )
    .unwrap_or_else(|| PathBuf::from("/root/.local/share/blindtext"))
    .join("voces")
}

/// The data of an `RHVoice` that is installed apart, if there is one.
pub fn rhvoice_data() -> Option<PathBuf> {
    let named = std::env::var_os(RHVOICE_DATA).map(PathBuf::from);
    named.or_else(|| {
        let system = Path::new(RHVOICE_SYSTEM);
        system.is_dir().then(|| system.to_owned())
    })
}

/// Every voice that there is now.
pub fn shelf() -> VoiceShelf {
    look_for_voices(
        &[home_path(PLAIN_FOLDER), package_folder()],
        rhvoice_data().as_deref(),
    )
}

/// A voice that can be chosen, or one that is not whole.
pub enum NextVoice {
    Whole(ReaderVoice),
    /// Its name in the folder, which may not fit in a preference, and what it lacks.
    Incomplete(ReaderVoice, String, String),
}

/// The voice that comes after another one. After the last one comes eSpeak again.
///
/// `told` is the name in the folder of the last one that was not whole: two long names may have the
/// same beginning.
pub fn next_voice(
    shelf: &VoiceShelf,
    after: &ReaderVoice,
    told: Option<&str>,
    language: SessionLanguage,
) -> Option<NextVoice> {
    let all: Vec<_> = order(shelf);
    let by_name = told.and_then(|told| {
        all.iter()
            .position(|(_, found)| found.is_some_and(|found| found.name == told))
    });
    // one that can speak goes first: the cut name of another one may look the same
    let is_same = |voice: &ReaderVoice| same_voice(voice, after, shelf);
    let is_ready = |found: Option<&ShelfVoice>| found.is_none_or(|found| found.source.is_ok());
    let place = by_name
        .or_else(|| {
            all.iter()
                .position(|(voice, found)| is_ready(*found) && is_same(voice))
        })
        .or_else(|| all.iter().position(|(voice, _)| is_same(voice)));
    let next = place.map_or(0, |place| (place + 1) % all.len());
    if place == Some(next) {
        return None;
    }
    let (voice, found) = all.get(next)?;
    let missing = found.and_then(|found| Some((found, lack_text(found, language)?)));
    Some(match missing {
        Some((found, text)) => NextVoice::Incomplete(*voice, found.name.clone(), text),
        None => NextVoice::Whole(*voice),
    })
}

// eSpeak first, and then the others by their names. After Daniela comes her mix with eSpeak.
fn order(shelf: &VoiceShelf) -> Vec<(ReaderVoice, Option<&ShelfVoice>)> {
    let mut all = vec![(ReaderVoice::Espeak, None)];
    for found in shelf.voices() {
        let voice = if found.name == DANIELA {
            ReaderVoice::Daniela
        } else {
            ReaderVoice::Installed(
                found
                    .saved_name()
                    .unwrap_or_else(|| VoiceName::cut(&found.name)),
            )
        };
        all.push((voice, Some(found)));
        if voice == ReaderVoice::Daniela && found.source.is_ok() {
            all.push((ReaderVoice::Mixed, None));
        }
    }
    all
}

/// Tells whether a voice is in the folder with nothing missing.
pub fn is_whole(voice: &ReaderVoice, shelf: &VoiceShelf) -> bool {
    order(shelf).iter().any(|(other, found)| {
        same_voice(other, voice, shelf) && found.is_some_and(|found| found.source.is_ok())
    })
}

/// The voice with the name that it has now, which is the one to hear.
pub fn as_heard(voice: ReaderVoice, shelf: &VoiceShelf) -> ReaderVoice {
    let ReaderVoice::Installed(name) = &voice else {
        return voice;
    };
    let shown = shelf.voice(name.as_text());
    let shown = shown.and_then(|found| VoiceName::new(&found.name));
    shown.map_or(voice, ReaderVoice::Installed)
}

/// Tells whether two voices are the same one of the folder, whatever each one calls it.
///
/// `rhvoice` is Mateo, or the first one of `RHVoice` if he is not there.
pub fn same_voice(one: &ReaderVoice, other: &ReaderVoice, shelf: &VoiceShelf) -> bool {
    let found = |voice: &ReaderVoice| match voice {
        ReaderVoice::Installed(name) => shelf.voice(name.as_text()),
        ReaderVoice::Rhvoice => shelf.usual_rhvoice(),
        _ => None,
    };
    let name = |voice| found(voice).map(|voice| &voice.name);
    one == other || name(one).is_some_and(|one| Some(one) == name(other))
}

/// What a voice lacks, as a phrase, if it lacks anything.
fn lack_text(found: &ShelfVoice, language: SessionLanguage) -> Option<String> {
    let lack = match found.source.as_ref().err()? {
        Lack::File(file) => VoiceLack::File(file),
        Lack::Language(spoken) => VoiceLack::Language(spoken),
        Lack::Damaged => VoiceLack::Damaged,
        Lack::Unsupported => VoiceLack::Unsupported,
        Lack::Name => VoiceLack::Name,
    };
    Some(incomplete(&found.name, lack, language))
}

/// The name that is kept for a voice, or why it cannot be chosen.
pub fn check_name(
    name: &VoiceName,
    shelf: &VoiceShelf,
    language: SessionLanguage,
) -> Result<VoiceName, String> {
    let Some(found) = shelf.voice(name.as_text()) else {
        let voices = shelf.voices().iter();
        let whole = voices.filter(|voice| voice.source.is_ok());
        let mut others: Vec<_> = ["espeak", "daniela", "mixta", "rhvoice"].into();
        others.extend(
            whole
                .map(|voice| voice.name.as_str())
                .filter(|name| *name != DANIELA),
        );
        return Err(unknown(name.as_text(), &others, language));
    };
    match lack_text(found, language) {
        Some(text) => Err(text),
        None => Ok(found.saved_name().unwrap_or(*name)),
    }
}

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const SPANISH: SessionLanguage = SessionLanguage::Spanish;

    // A folder with two voices of RHVoice, and only one of them with its language.
    fn folder() -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        for (file, text) in [
            ("alan/voice.info", "name=Alan\nlanguage=English\n"),
            ("mateo/voice.info", "name=Mateo\nlanguage=Spanish\n"),
            ("es/language.info", "name=Spanish\n"),
        ] {
            let path = folder.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        folder
    }

    fn installed(name: &str) -> ReaderVoice {
        ReaderVoice::Installed(VoiceName::new(name).unwrap())
    }

    // The voices go round, and the one that is not whole is told without choosing it.
    #[test]
    fn the_voices_go_round() {
        let folder = folder();
        let shelf = look_for_voices(&[folder.path().to_owned()], None);
        let next = |after: &ReaderVoice| match next_voice(&shelf, after, None, SPANISH) {
            Some(NextVoice::Whole(voice)) => (voice, String::new()),
            Some(NextVoice::Incomplete(voice, _, text)) => (voice, text),
            None => panic!("there are other voices"),
        };
        let lack = "A la voz Alan le falta el idioma English de RHVoice.";
        assert_eq!(
            next(&ReaderVoice::Espeak),
            (installed("Alan"), lack.to_owned())
        );
        assert_eq!(next(&installed("alan")).0, installed("Mateo"));
        assert_eq!(next(&installed("Mateo")).0, ReaderVoice::Espeak);
        assert_eq!(next(&ReaderVoice::Rhvoice).0, ReaderVoice::Espeak);
        assert_eq!(next(&installed("deleted")).0, ReaderVoice::Espeak);
        let empty = VoiceShelf::default();
        assert!(next_voice(&empty, &ReaderVoice::Espeak, None, SPANISH).is_none());
    }

    // The voice that did not load is tried again only if nothing of it is missing.
    #[test]
    fn only_a_whole_voice_is_tried_again() {
        let folder = folder();
        let shelf = look_for_voices(&[folder.path().to_owned()], None);
        for (voice, expected) in [
            (installed("Mateo"), true),
            (ReaderVoice::Rhvoice, true),
            (installed("Alan"), false),
            (installed("deleted"), false),
            (ReaderVoice::Mixed, false),
        ] {
            assert_eq!(is_whole(&voice, &shelf), expected, "{voice:?}");
        }
    }

    // Files called like an engine do not stop the key, and each voice opens by its own name.
    #[test]
    fn the_key_goes_out_of_every_voice() {
        let folder = tempfile::tempdir().unwrap();
        // two names that begin in the same way are cut to the same one
        let long = ["x", "y"].map(|end| "b".repeat(63) + end);
        for name in [
            "es_AR-daniela-high",
            "es_ES-mixta-medium",
            "es_MX-ald-low",
            &long[0],
            &long[1],
        ] {
            let card = r#"{"audio":{"sample_rate":22050},"espeak":{"voice":"es"},"num_symbols":256,
                "num_speakers":1,"phoneme_id_map":{"_":[0],"^":[1],"$":[2]}}"#;
            std::fs::write(folder.path().join(format!("{name}.onnx")), "x").unwrap();
            std::fs::write(folder.path().join(format!("{name}.onnx.json")), card).unwrap();
        }
        let shelf = look_for_voices(&[folder.path().to_owned()], None);
        let mut told = ReaderVoice::Espeak;
        let mut round = Vec::new();
        let (mut name, mut incomplete) = (None, Vec::new());
        for _ in 0..7 {
            told = match next_voice(&shelf, &told, name.as_deref(), SPANISH).unwrap() {
                NextVoice::Whole(voice) => {
                    name = None;
                    voice
                }
                NextVoice::Incomplete(voice, called, text) => {
                    assert!(text.contains(&called));
                    incomplete.push(called.clone());
                    name = Some(called);
                    voice
                }
            };
            round.push(told);
        }
        assert_eq!(incomplete, long);
        let ald = installed("es_MX-ald-low");
        assert_eq!(as_heard(ald, &shelf), installed("ald"));
        let expected = [
            ald,
            installed(&long[0][..63]),
            installed(&long[0][..63]),
            ReaderVoice::Daniela,
            ReaderVoice::Mixed,
            installed("es_ES-mixta-medium"),
            ReaderVoice::Espeak,
        ];
        assert_eq!(round, expected);
    }

    // The terminal takes a name with or without capitals, and says which ones there are.
    #[test]
    fn a_name_has_to_be_of_a_voice() {
        let folder = folder();
        let shelf = look_for_voices(&[folder.path().to_owned()], None);
        let check = |name| check_name(&VoiceName::new(name).unwrap(), &shelf, SPANISH);
        assert_eq!(check("MATEO").unwrap().as_text(), "Mateo");
        assert!(check("alan").unwrap_err().contains("English"));
        let unknown = check("expeak").unwrap_err();
        assert_eq!(
            unknown,
            "No hay una voz expeak. Las que hay son: espeak, daniela, mixta, rhvoice, Mateo."
        );
    }
}
