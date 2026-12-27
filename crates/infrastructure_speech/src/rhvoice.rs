//! Mateo adapter to the reader's order, cut and PCM queue.

use std::ffi::CString;
use std::path::Path;

use domain::SpeechRate;

use crate::{ConfigurationEspeak, ErrorEngineSpeech, Espeak};

/// Keeps the native engine in its worker and shares the PCM transport with eSpeak.
pub struct Rhvoice(pub(crate) Espeak);

impl Rhvoice {
    /// Loads Mateo from the system data or from the indicated directory.
    ///
    /// # Errors
    /// Reports whether the directory is invalid, the library or voice is missing, or the worker
    /// cannot start.
    pub fn make(
        project_data: Option<&Path>,
        rate: SpeechRate,
        config: ConfigurationEspeak,
    ) -> Result<Self, ErrorEngineSpeech> {
        let project_data = project_data.map(path_of_data).transpose()?;
        let speed = f64::from(rate.percentage()) / 100.0;
        crate::espeak::create_worker_rhvoice(project_data, speed, config).map(Self)
    }
}

fn path_of_data(file_path: &Path) -> Result<CString, ErrorEngineSpeech> {
    let file_path = file_path.to_str().ok_or(ErrorEngineSpeech::Configuration)?;
    CString::new(file_path).map_err(|_| ErrorEngineSpeech::Configuration)
}
