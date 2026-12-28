//! The voices that the user added: where they are, which one comes next and what each one lacks.

use std::path::{Path, PathBuf};

use domain::{ReaderVoice, VoiceName};
use infrastructure_speech::voice_folder::{Lack, ShelfVoice, VoiceShelf, look_for_voices};
use messages::language::SessionLanguage;
use messages::voices::{VoiceLack, incomplete, unknown};

/// The folder in plain sight where the user leaves the voices, inside the one of the user.
const PLAIN_FOLDER: &str = "BlindText";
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
    Incomplete(ReaderVoice, String),
}

/// The voice that comes after another one. After the last one comes eSpeak again.
pub fn next_voice(
    shelf: &VoiceShelf,
    after: &ReaderVoice,
    language: SessionLanguage,
) -> Option<NextVoice> {
    let all: Vec<_> = order(shelf);
    let place = all
        .iter()
        .position(|(voice, _)| same_voice(voice, after, shelf));
    let next = place.map_or(0, |place| (place + 1) % all.len());
    if place == Some(next) {
        return None;
    }
    let (voice, found) = all.get(next)?;
    let missing = found.and_then(|found| lack_text(found, language));
    Some(match missing {
        Some(text) => NextVoice::Incomplete(*voice, text),
        None => NextVoice::Whole(*voice),
    })
}

// eSpeak first, and then the others by their names. After Daniela comes her mix with eSpeak.
fn order(shelf: &VoiceShelf) -> Vec<(ReaderVoice, Option<&ShelfVoice>)> {
    let mut all = vec![(ReaderVoice::Espeak, None)];
    for found in shelf.voices() {
        let named = infrastructure_config::speech_per_name(&found.name);
        let Some(voice) = named.filter(|voice| *voice != ReaderVoice::Espeak) else {
            continue;
        };
        all.push((voice, Some(found)));
        if voice == ReaderVoice::Daniela && found.source.is_ok() {
            all.push((ReaderVoice::Mixed, None));
        }
    }
    all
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
    };
    Some(incomplete(&found.name, lack, language))
}

/// The voice with the name as its files have it, or why it cannot be chosen.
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
                .filter(|name| *name != "daniela"),
        );
        return Err(unknown(name.as_text(), &others, language));
    };
    match lack_text(found, language) {
        Some(text) => Err(text),
        None => Ok(VoiceName::new(&found.name).unwrap_or(*name)),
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
        let next = |after: &ReaderVoice| match next_voice(&shelf, after, SPANISH) {
            Some(NextVoice::Whole(voice)) => (voice, String::new()),
            Some(NextVoice::Incomplete(voice, text)) => (voice, text),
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
        assert!(next_voice(&empty, &ReaderVoice::Espeak, SPANISH).is_none());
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
