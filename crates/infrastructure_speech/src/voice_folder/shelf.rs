//! The voices found, each one with a name that no other has.

use std::collections::HashSet;
use std::path::PathBuf;

/// Where a voice is and how to load it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VoiceSource {
    Piper {
        json: PathBuf,
        model: PathBuf,
        /// The one that is wanted, in a voice whose card names several.
        speaker: Option<i64>,
    },
    PiperSplit {
        json: PathBuf,
        encoder: PathBuf,
        decoder: PathBuf,
    },
    Rhvoice,
}

impl VoiceSource {
    // The same file with another speaker. The other voices have only one.
    pub(super) fn with_speaker(&self, number: i64) -> Self {
        let mut source = self.clone();
        if let Self::Piper { speaker, .. } = &mut source {
            *speaker = Some(number);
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
    /// A voice of another kind.
    Unsupported,
}

/// A voice of the folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShelfVoice {
    pub name: String,
    pub source: Result<VoiceSource, Lack>,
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

pub(super) struct Candidate {
    pub name: String,
    /// The file that it comes from, which may have several speakers.
    pub file: String,
    pub full_name: String,
    pub source: Result<VoiceSource, Lack>,
}

impl Candidate {
    pub(super) fn incomplete(name: String, lack: Lack) -> Self {
        Self {
            full_name: name.clone(),
            file: name.clone(),
            name,
            source: Err(lack),
        }
    }
}

impl VoiceShelf {
    // A name that two voices would share gives its place to the whole one of each.
    pub(super) fn new(candidates: Vec<Candidate>, resources: Vec<PathBuf>) -> Self {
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
                voices.push(ShelfVoice {
                    name: name.clone(),
                    source: voice.source,
                    short_name: voice.name,
                    full_name: voice.full_name,
                });
            }
        }
        voices.sort_by_cached_key(|voice| voice.name.to_lowercase());
        Self {
            voices,
            rhvoice: RhvoiceSource { resources },
        }
    }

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

    #[must_use]
    pub const fn rhvoice(&self) -> &RhvoiceSource {
        &self.rhvoice
    }
}

// Of several copies of a voice only one counts, and never one that is not whole.
fn without_copies(candidates: Vec<Candidate>) -> Vec<Candidate> {
    let whole = candidates.iter().filter(|voice| voice.source.is_ok());
    let whole: HashSet<_> = whole.map(|voice| voice.file.to_lowercase()).collect();
    let mut taken = HashSet::new();
    let mut is_needed = |voice: &Candidate| {
        (voice.source.is_ok() || !whole.contains(&voice.file.to_lowercase()))
            && taken.insert(voice.full_name.to_lowercase())
    };
    let mut candidates = candidates;
    candidates.retain(&mut is_needed);
    candidates
}

fn same_name(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}
