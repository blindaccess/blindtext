//! The voices found, each one with a name that no other has.

use std::collections::HashSet;
use std::path::PathBuf;

use domain::VoiceName;

/// One of the speakers of a voice. Its number is only good for the card that gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Speaker {
    pub number: i64,
    pub name: String,
}

/// Where a voice is and how to load it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VoiceSource {
    Piper {
        json: PathBuf,
        model: PathBuf,
        /// The one that is wanted, in a voice whose card names several.
        speaker: Option<Speaker>,
    },
    PiperSplit {
        json: PathBuf,
        encoder: PathBuf,
        decoder: PathBuf,
    },
    Rhvoice,
}

impl VoiceSource {
    /// The same file with another speaker. The other voices have only one.
    #[must_use]
    pub fn with_speaker(&self, number: i64, name: &str) -> Self {
        let mut source = self.clone();
        if let Self::Piper { speaker, .. } = &mut source {
            let name = name.to_owned();
            *speaker = Some(Speaker { number, name });
        }
        source
    }
}

/// What does not let a voice be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lack {
    /// The other file of the voice.
    File(String),
    /// The language of `RHVoice` that the voice speaks.
    Language(String),
    /// A file that cannot be read whole.
    Damaged,
    /// There is no space to unpack it.
    Room,
    /// Its `.zip` cannot be read, or nothing can be written beside it.
    Permission,
    /// Its `.zip` could not be unpacked, and nobody knows that the file is wrong.
    Unpacked,
    /// A file that has the name of the folder where its `.zip` would be unpacked.
    Place,
    /// A voice of another kind.
    Unsupported,
    /// A name that a preference cannot carry, because it is too long or is the one of an engine.
    Name,
}

/// A voice of the folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShelfVoice {
    pub name: String,
    pub source: Result<VoiceSource, Lack>,
    /// It comes up when the voices are gone through. One that does not is still found by its name.
    pub is_listed: bool,
    /// The names that it may have had, according to the voices that were beside it.
    short_name: String,
    full_name: String,
}

/// What `RHVoice` needs to know to load a voice of the folder.
#[derive(Clone, Debug, Default)]
pub struct RhvoiceSource {
    /// The folders of the languages and voices that are not in its own data.
    pub resources: Vec<PathBuf>,
}

/// Every voice, in the order of their names.
#[derive(Clone, Debug, Default)]
pub struct VoiceShelf {
    voices: Vec<ShelfVoice>,
    rhvoice: RhvoiceSource,
}

/// A voice of a folder, before its name is compared with the others.
pub struct Candidate {
    pub name: String,
    /// The file that it comes from, which may have several speakers.
    pub file: String,
    /// Its name with all that tells it from others.
    pub full_name: String,
    pub source: Result<VoiceSource, Lack>,
    /// Whether it comes up when the voices are gone through. A file may have hundreds of speakers.
    pub is_listed: bool,
}

/// The names that the preferences and the command line give to the engines, which no file can take.
const ENGINES: [&str; 4] = ["espeak", "mixta", "mixed", "rhvoice"];
/// The voice that has an engine of its own, by the name of her file.
const DANIELA: (&str, &str) = ("daniela", "es_AR-daniela-high");

/// Tells whether the name of a file is of an engine, and would be taken for it.
#[must_use]
pub fn is_reserved(name: &str, file: &str) -> bool {
    let is = |other: &str| same_name(name, other);
    ENGINES.iter().any(|engine| is(engine)) || is(DANIELA.0) && !same_name(file, DANIELA.1)
}

impl ShelfVoice {
    /// The name that a preference keeps. It is the one of the file, which does not change when
    /// another quality of the voice comes.
    #[must_use]
    pub fn saved_name(&self) -> Option<VoiceName> {
        VoiceName::new(&self.full_name).or_else(|| VoiceName::new(&self.name))
    }
}

impl Candidate {
    /// A voice that lacks something.
    #[must_use]
    pub fn incomplete(name: String, lack: Lack) -> Self {
        Self {
            full_name: name.clone(),
            file: name.clone(),
            name,
            source: Err(lack),
            is_listed: true,
        }
    }
}

impl VoiceShelf {
    /// Gives a name to each one. If two voices would share it, each one has its whole name.
    #[must_use]
    pub fn new(candidates: Vec<Candidate>, resources: Vec<PathBuf>) -> Self {
        let candidates = without_copies(candidates);
        let names: Vec<_> = candidates
            .iter()
            .map(|voice| voice.name.to_lowercase())
            .collect();
        let shared = |name: &str| {
            let name = name.to_lowercase();
            names.iter().filter(|other| **other == name).count() > 1
        };
        let mut voices: Vec<ShelfVoice> = Vec::with_capacity(candidates.len());
        for voice in candidates {
            let name = if shared(&voice.name) {
                &voice.full_name
            } else {
                &voice.name
            };
            if voices.iter().all(|other| !same_name(&other.name, name)) {
                let mut found = ShelfVoice {
                    name: name.clone(),
                    source: voice.source,
                    is_listed: voice.is_listed,
                    short_name: voice.name,
                    full_name: voice.full_name,
                };
                if found.saved_name().is_none() {
                    found.source = Err(Lack::Name);
                }
                voices.push(found);
            }
        }
        voices.sort_by_cached_key(|voice| voice.name.to_lowercase());
        Self {
            voices,
            rhvoice: RhvoiceSource { resources },
        }
    }

    /// Every voice, whole or not.
    #[must_use]
    pub fn voices(&self) -> &[ShelfVoice] {
        &self.voices
    }

    /// The voice of this name, with capitals or without them.
    ///
    /// Its name changes when another quality of it comes or goes, so the one that was saved is
    /// also looked for among the names that it may have had.
    #[must_use]
    pub fn voice(&self, name: &str) -> Option<&ShelfVoice> {
        let of = |its: fn(&ShelfVoice) -> &str| {
            let called = self
                .voices
                .iter()
                .filter(move |voice| same_name(its(voice), name));
            called.min_by_key(|voice| voice.source.is_err())
        };
        of(|voice| &voice.name)
            .or_else(|| of(|voice| &voice.full_name))
            .or_else(|| of(|voice| &voice.short_name))
    }

    /// The voice of `RHVoice` that speaks when none was asked for: Mateo, or the first one.
    #[must_use]
    pub fn usual_rhvoice(&self) -> Option<&ShelfVoice> {
        let mut of_rhvoice = self
            .voices
            .iter()
            .filter(|voice| voice.source == Ok(VoiceSource::Rhvoice));
        let first = of_rhvoice.next();
        first
            .into_iter()
            .chain(of_rhvoice)
            .find(|voice| voice.name == "Mateo")
            .or(first)
    }

    /// What `RHVoice` needs to load the ones of the folder.
    #[must_use]
    pub const fn rhvoice(&self) -> &RhvoiceSource {
        &self.rhvoice
    }
}

// Of several copies of a voice only one counts, and never one that is not whole.
fn without_copies(candidates: Vec<Candidate>) -> Vec<Candidate> {
    let whole = || candidates.iter().filter(|voice| voice.source.is_ok());
    let whole_files: HashSet<_> = whole().map(|voice| voice.file.to_lowercase()).collect();
    // a damaged file may have the name of a speaker of another one
    let whole_names: HashSet<_> = whole()
        .map(|voice| voice.full_name.to_lowercase())
        .collect();
    let mut taken = HashSet::new();
    let mut is_needed = |voice: &Candidate| {
        let full_name = voice.full_name.to_lowercase();
        let is_covered =
            whole_files.contains(&voice.file.to_lowercase()) || whole_names.contains(&full_name);
        (voice.source.is_ok() || !is_covered) && taken.insert(full_name)
    };
    let mut candidates = candidates;
    candidates.retain(&mut is_needed);
    candidates
}

fn same_name(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}
