//! `RHVoice` adapter to the reader's order, cut and PCM queue.

use std::ffi::CString;
use std::path::{Path, PathBuf};

use domain::SpeechRate;
use ffi_rhvoice::RequestRhvoice;

use crate::{ConfigurationEspeak, ErrorEngineSpeech, Espeak};

/// Keeps the native engine in its worker and shares the PCM transport with eSpeak.
pub struct Rhvoice(pub(crate) Espeak);

/// Which voice of `RHVoice` is wanted and where it may be.
#[derive(Clone, Debug, Default)]
pub struct RhvoiceVoice {
    /// The folder with the libraries; without them, the installed ones are used.
    pub libraries: Option<PathBuf>,
    /// The folder with every language and voice; without it, the one of the library.
    pub data: Option<PathBuf>,
    /// The folders of the languages and voices that the user added.
    pub resources: Vec<PathBuf>,
    /// The name of the voice; without it, Mateo, or the first one if he is not there.
    pub name: Option<String>,
}

impl Rhvoice {
    /// Loads a voice.
    ///
    /// # Errors
    /// Reports whether a path is invalid, the library or voice is missing, or the worker cannot
    /// start.
    pub fn make(
        voice: RhvoiceVoice,
        rate: SpeechRate,
        config: ConfigurationEspeak,
    ) -> Result<Self, ErrorEngineSpeech> {
        let resources = voice.resources.iter().map(|path| path_of_data(path));
        let request = RequestRhvoice {
            data: voice.data.as_deref().map(path_of_data).transpose()?,
            resources: resources.collect::<Result<_, _>>()?,
            voice: voice.name.map(text_of_data).transpose()?,
            libraries: voice.libraries,
            speed: f64::from(rate.percentage()) / 100.0,
        };
        crate::espeak::create_worker_rhvoice(request, config).map(Self)
    }
}

fn path_of_data(file_path: &Path) -> Result<CString, ErrorEngineSpeech> {
    text_of_data(file_path.to_str().ok_or(ErrorEngineSpeech::Configuration)?)
}

fn text_of_data(text: impl Into<Vec<u8>>) -> Result<CString, ErrorEngineSpeech> {
    CString::new(text).map_err(|_| ErrorEngineSpeech::Configuration)
}
