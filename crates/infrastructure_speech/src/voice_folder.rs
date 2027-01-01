//! The voices that the user puts in a folder. The reader takes them as they are downloaded.
//!
//! - Piper: `NAME.onnx` and `NAME.onnx.json`, loose or in a folder of their own.
//! - `RHVoice`: the `.zip` of a voice or of a language, or its folder already unpacked.
//!
//! Looking never fails: what cannot be used is told as an incomplete voice with what it lacks.

mod archive;
mod rhvoice_info;

use std::path::{Path, PathBuf};

use application_layer::voice_choice::{Candidate, Lack, VoiceShelf, VoiceSource, is_reserved};
use rhvoice_info::InfoRhvoice;

use crate::piper::{ConfigurationPiper, MAX_BYTES_JSON};

/// Folders inside the one of the voices where something is still looked for.
const DEPTH: usize = 2;
/// More files than any of the folders of voices has, so that another folder does not hold the reader.
const MOST_ENTRIES: usize = 4096;
/// The most speakers of one file that come up one by one. The others are chosen by their names.
const MOST_SPEAKERS: usize = 8;
/// The folder where the package of Daniela leaves her two graphs.
const SPLIT_FOLDER: &str = "transmision";

/// Unpacks what is new in the folders and tells every voice of them.
///
/// `system` is the data folder of an `RHVoice` that is already installed.
#[must_use]
pub fn look_for_voices(folders: &[PathBuf], system: Option<&Path>) -> VoiceShelf {
    let mut found = Found::default();
    if let Some(system) = system {
        found.walk(&system.join("languages"), 1);
        found.walk(&system.join("voices"), 1);
        found.mark_as_installed();
    }
    let mut refused = Vec::new();
    for folder in folders {
        // a folder full of other files does not hide the voices of the next one
        found.entries = 0;
        refused.extend(archive::unpack_new(folder));
        found.walk(folder, DEPTH);
    }
    let candidates = found.candidates(refused);
    VoiceShelf::new(candidates, found.resources())
}

/// What the folders have, before knowing whether each voice is whole.
#[derive(Default)]
struct Found {
    entries: usize,
    /// The files of Piper by their path without extensions.
    piper: std::collections::BTreeMap<PathBuf, FilesPiper>,
    languages: Vec<(InfoRhvoice, PathBuf)>,
    voices: Vec<(InfoRhvoice, PathBuf)>,
    /// How many of the languages and voices come from the installed `RHVoice`.
    installed: (usize, usize),
}

#[derive(Default)]
struct FilesPiper {
    model: bool,
    json: bool,
}

impl Found {
    // Go over a folder and the ones inside it, in order.
    fn walk(&mut self, folder: &Path, depth: usize) {
        let Ok(entries) = std::fs::read_dir(folder) else {
            return;
        };
        let room = MOST_ENTRIES.saturating_sub(self.entries);
        let mut paths: Vec<_> = entries
            .flatten()
            .take(room)
            .map(|entry| entry.path())
            .collect();
        self.entries += paths.len();
        paths.sort();
        for path in paths {
            if hidden(&path) {
                continue;
            }
            if path.is_dir() {
                self.enter(&path, depth);
            } else {
                self.note_file(&path);
            }
        }
    }

    // A folder is a language, a voice, or a place where to go on looking.
    fn enter(&mut self, folder: &Path, depth: usize) {
        if let Some(info) = InfoRhvoice::read(&folder.join("voice.info")) {
            self.voices.push((info, folder.to_owned()));
        } else if let Some(info) = InfoRhvoice::read(&folder.join("language.info")) {
            self.languages.push((info, folder.to_owned()));
        } else if depth > 0 && folder.file_name().is_none_or(|name| name != SPLIT_FOLDER) {
            self.walk(folder, depth - 1);
        }
    }

    fn note_file(&mut self, path: &Path) {
        let Some(text) = path.to_str() else {
            return;
        };
        if let Some(base) = text.strip_suffix(".onnx.json") {
            self.piper.entry(base.into()).or_default().json = true;
        } else if let Some(base) = text.strip_suffix(".onnx") {
            // a broken link or a pipe does not hide another copy that can be opened
            let can_open = path.is_file() && std::fs::File::open(path).is_ok();
            self.piper.entry(base.into()).or_default().model |= can_open;
        }
    }

    fn mark_as_installed(&mut self) {
        self.installed = (self.languages.len(), self.voices.len());
    }

    // Tell whether the language of a voice of `RHVoice` is there.
    fn can_speak(&self, voice: &InfoRhvoice) -> bool {
        let language = voice.language.as_deref().unwrap_or_default();
        self.languages
            .iter()
            .any(|(known, _)| known.name == language)
    }

    // The folders that `RHVoice` does not know by itself, without repeating any. Of several copies of a
    // voice it gets the one that the shelf gives as whole.
    fn resources(&self) -> Vec<PathBuf> {
        let languages = new_ones(&self.languages, self.installed.0, |_| true);
        languages
            .chain(new_ones(&self.voices, self.installed.1, |voice| {
                self.can_speak(voice)
            }))
            .cloned()
            .collect()
    }

    // Every voice, whole or not.
    fn candidates(&self, refused: Vec<(String, Lack)>) -> Vec<Candidate> {
        let mut candidates: Vec<_> = refused
            .into_iter()
            .map(|(name, lack)| Candidate::incomplete(name, lack))
            .collect();
        for (info, _) in &self.voices {
            let language = info.language.as_deref().unwrap_or_default();
            let known = self.can_speak(info);
            // the preferences would take a voice called like an engine for that engine
            if is_reserved(&info.name, &info.name) {
                let name = format!("{} (RHVoice)", info.name);
                candidates.push(Candidate::incomplete(name, Lack::Name));
                continue;
            }
            candidates.push(Candidate {
                name: info.name.clone(),
                full_name: info.name.clone(),
                file: info.name.clone(),
                source: if known {
                    Ok(VoiceSource::Rhvoice)
                } else {
                    Err(Lack::Language(language.to_owned()))
                },
                is_listed: true,
            });
        }
        for (base, files) in &self.piper {
            piper_candidates(base, files, &mut candidates);
        }
        candidates
    }
}

// The ones after the installed ones that can be used and whose name is not there yet.
fn new_ones(
    all: &[(InfoRhvoice, PathBuf)],
    installed: usize,
    is_usable: impl Fn(&InfoRhvoice) -> bool,
) -> impl Iterator<Item = &PathBuf> {
    let mut taken = std::collections::HashSet::new();
    let usable = all
        .iter()
        .enumerate()
        .filter(move |(_, (info, _))| is_usable(info) && taken.insert(info.name.to_lowercase()));
    usable
        .filter(move |(index, _)| *index >= installed)
        .map(|(_, (_, path))| path)
}

// One voice for each speaker of the file, or what the file lacks.
fn piper_candidates(base: &Path, files: &FilesPiper, candidates: &mut Vec<Candidate>) {
    let file = base.file_name().unwrap_or_default().to_string_lossy();
    // a file called like an engine keeps its extension, to be told from it
    let mut full_name = file.to_string();
    if is_reserved(&full_name, &file) {
        full_name.push_str(".onnx");
    }
    let short = short_name(&file);
    let name = if is_reserved(short, &file) {
        &full_name
    } else {
        short
    };
    let mut add = |speaker: &str, source, is_listed| {
        candidates.push(Candidate {
            name: format!("{name}{speaker}"),
            full_name: format!("{full_name}{speaker}"),
            file: file.to_string(),
            source,
            is_listed,
        });
    };
    match piper_source(base, &file, files) {
        Ok((source, speakers)) if speakers.is_empty() => add("", Ok(source), true),
        Ok((source, speakers)) => {
            for (number, (place, speaker)) in (0..).zip(speakers.iter().enumerate()) {
                add(
                    &format!(" {speaker}"),
                    Ok(source.with_speaker(number, speaker)),
                    place < MOST_SPEAKERS,
                );
            }
        }
        Err(lack) => add("", Err(lack), true),
    }
}

// The files of a voice of Piper and its speakers, if every one is there.
fn piper_source(
    base: &Path,
    full_name: &str,
    files: &FilesPiper,
) -> Result<(VoiceSource, Vec<String>), Lack> {
    if !files.json {
        return Err(Lack::File(format!("{full_name}.onnx.json")));
    }
    let with = |extension: &str| {
        let mut path = base.as_os_str().to_owned();
        path.push(extension);
        PathBuf::from(path)
    };
    let json = with(".onnx.json");
    let split = base.with_file_name(SPLIT_FOLDER);
    let [encoder, decoder] =
        ["encoder", "decoder"].map(|part| split.join(format!("{full_name}.{part}.onnx")));
    let is_split = encoder.is_file() && decoder.is_file();
    if !files.model && !is_split {
        return Err(Lack::File(format!("{full_name}.onnx")));
    }
    let speakers = speakers_of(&json)?;
    // the two parts speak with only one voice, and the whole model lets choose among several
    if is_split && speakers.len() < 2 {
        let source = VoiceSource::PiperSplit {
            json,
            encoder,
            decoder,
        };
        return Ok((source, Vec::new()));
    }
    if !files.model {
        return Err(Lack::Unsupported);
    }
    let (model, speaker) = (with(".onnx"), None);
    Ok((
        VoiceSource::Piper {
            json,
            model,
            speaker,
        },
        speakers,
    ))
}

// The names of the speakers, if the reader understands the voice.
fn speakers_of(json: &Path) -> Result<Vec<String>, Lack> {
    let bytes = ffi_linux::read_regular(json, MAX_BYTES_JSON as u64).map_err(|_| Lack::Damaged)?;
    let configuration = ConfigurationPiper::from_json(&bytes).map_err(|_| Lack::Unsupported)?;
    Ok(configuration.speakers().to_vec())
}

// Piper calls its voices `language_COUNTRY-name-quality`; the name is what is said of them.
fn short_name(full_name: &str) -> &str {
    let mut parts = full_name.split('-');
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(language), Some(name), Some(_), None) if language.contains('_') => name,
        _ => full_name,
    }
}

// A name with a dot in front is of another program, or of something not finished.
fn hidden(path: &Path) -> bool {
    path.file_name()
        .is_none_or(|name| name.as_encoded_bytes().starts_with(b"."))
}

#[cfg(test)]
mod test_suite;
