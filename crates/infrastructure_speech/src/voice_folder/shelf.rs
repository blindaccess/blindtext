//! The voices found, each one with a name that no other has.

use std::path::PathBuf;

/// Where a voice is and how to load it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VoiceSource {
    Piper {
        json: PathBuf,
        model: PathBuf,
        speaker: i64,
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
            *speaker = number;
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
    pub full_name: String,
    pub source: Result<VoiceSource, Lack>,
}

impl Candidate {
    pub(super) fn incomplete(name: String, lack: Lack) -> Self {
        Self {
            full_name: name.clone(),
            name,
            source: Err(lack),
        }
    }
}

impl VoiceShelf {
    // A name that two voices would share gives its place to the whole one of each.
    pub(super) fn new(candidates: Vec<Candidate>, resources: Vec<PathBuf>) -> Self {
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
                voice.full_name
            } else {
                voice.name
            };
            if voices.iter().all(|other| !same_name(&other.name, &name)) {
                let source = voice.source;
                voices.push(ShelfVoice { name, source });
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
    #[must_use]
    pub fn voice(&self, name: &str) -> Option<&ShelfVoice> {
        self.voices
            .iter()
            .find(|voice| same_name(&voice.name, name))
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

fn same_name(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}
