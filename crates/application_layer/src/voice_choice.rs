//! Which voice comes next, and what each one lacks.

mod shelf;

use domain::{ReaderVoice, VoiceName};
use messages::language::SessionLanguage;
use messages::voices::{VoiceLack, incomplete, unknown};

pub use shelf::{
    Candidate, Lack, RhvoiceSource, ShelfVoice, Speaker, VoiceShelf, VoiceSource, is_reserved,
};

/// The voice that has an engine of its own, and a mix with eSpeak after it.
const DANIELA: &str = "daniela";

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
#[must_use]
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
    for found in shelf.voices().iter().filter(|found| found.is_listed) {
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
#[must_use]
pub fn is_whole(voice: &ReaderVoice, shelf: &VoiceShelf) -> bool {
    order(shelf).iter().any(|(other, found)| {
        // the mix is only there with a whole Daniela
        same_voice(other, voice, shelf)
            && found.map_or(*other == ReaderVoice::Mixed, |found| found.source.is_ok())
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
#[must_use]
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
        Lack::Room => VoiceLack::Room,
        Lack::Permission => VoiceLack::Permission,
        Lack::Unpacked => VoiceLack::Unpacked,
        Lack::Place => VoiceLack::Place,
        Lack::Unsupported => VoiceLack::Unsupported,
        Lack::Name => VoiceLack::Name,
    };
    Some(incomplete(&found.name, lack, language))
}

/// The name that is kept for a voice, or why it cannot be chosen.
///
/// # Errors
/// There is no voice with that name, or it is not whole.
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
