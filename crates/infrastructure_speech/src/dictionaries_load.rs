//! Proprietary loading of dictionaries by explicit keys, outside the fast path.

use std::collections::TryReserveError;
use std::path::Path;

use domain::{
    ApplicationDictionaryKey, CodeErrorLoadDictionaries, ErrorConfigurationDictionaries,
    validate_keys_dictionaries,
};

use crate::{DataDictionary, ErrorLoadDictionary};

const MAX_TOTAL_BYTES: usize = 4 * 1024 * 1024;

/// Associates a configured key with its file, without inferring application identities.
pub struct PathDictionaryApplication<'a> {
    pub keycode: &'a ApplicationDictionaryKey,
    pub file_path: &'a Path,
}

/// Lends a complete profile of the load, keeping its configured key and its data.
#[derive(Clone, Copy)]
pub struct ProfileDictionaryLoaded<'a> {
    pub keycode: &'a ApplicationDictionaryKey,
    pub project_data: &'a DataDictionary,
}

/// Locates a failure without keeping paths or file contents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceDictionary {
    Global,
    ApplicationInstance { item_index: usize },
}

#[derive(Debug, thiserror::Error)]
pub enum ErrorLoadDictionaries {
    #[error("voz.diccionarios.configuracion")]
    Configuration(#[source] ErrorConfigurationDictionaries),
    #[error("voz.diccionarios.carga({source_object:?})")]
    Load {
        source_object: SourceDictionary,
        #[source]
        cause: ErrorLoadDictionary,
    },
    #[error("voz.diccionarios.reserva")]
    Reserve(#[source] TryReserveError),
    #[error("voz.diccionarios.limite_total({source_object:?})")]
    LimitTotal { source_object: SourceDictionary },
}

impl ErrorLoadDictionaries {
    /// Classifies the failure so that the edge can resolve its text in the catalog.
    #[must_use]
    pub fn source_code(&self) -> CodeErrorLoadDictionaries {
        match self {
            Self::Configuration(error) => code_configuration(*error),
            Self::Load { cause, .. } => code_file(cause),
            Self::Reserve(_) => CodeErrorLoadDictionaries::Reserve,
            Self::LimitTotal { .. } => CodeErrorLoadDictionaries::LimitTotal,
        }
    }
}

/// Complete candidate to swap between announcements; does not modify a load in force.
///
/// Build and destroy outside the audio callback. The keys are configuration, and they do not prove
/// a persistent identity nor connect the production normalization: f15.018 partial.
pub struct LoadsDictionaries {
    global: DataDictionary,
    applications: Vec<(ApplicationDictionaryKey, DataDictionary)>,
}

impl LoadsDictionaries {
    /// Validates keys before reading, and requires all files to be within the bounds.
    ///
    /// # Errors
    /// Rejects configuration, reservation, reading, format or limit failures without returning
    /// partial loads.
    pub fn load_data(
        global: &Path,
        profiles: &[PathDictionaryApplication<'_>],
    ) -> Result<Self, ErrorLoadDictionaries> {
        validate_keys_dictionaries(profiles.iter().map(|user_profile| user_profile.keycode))
            .map_err(ErrorLoadDictionaries::Configuration)?;
        let mut applications = Vec::new();
        applications
            .try_reserve_exact(profiles.len())
            .map_err(ErrorLoadDictionaries::Reserve)?;
        let mut total = 0;
        let global = load_file(global, SourceDictionary::Global, &mut total)?;
        for (item_index, user_profile) in profiles.iter().enumerate() {
            let source_object = SourceDictionary::ApplicationInstance { item_index };
            let project_data = load_file(user_profile.file_path, source_object, &mut total)?;
            applications.push((user_profile.keycode.clone(), project_data));
        }
        Ok(Self {
            global,
            applications,
        })
    }

    /// Lends the global dictionary of the complete load.
    #[must_use]
    pub fn global(&self) -> &DataDictionary {
        &self.global
    }

    /// Lends keys and data in configuration order, without copying or reserving.
    pub fn applications(&self) -> impl ExactSizeIterator<Item = ProfileDictionaryLoaded<'_>> + '_ {
        self.applications
            .iter()
            .map(|(keycode, project_data)| ProfileDictionaryLoaded {
                keycode,
                project_data,
            })
    }
}

fn load_file(
    file_path: &Path,
    source_object: SourceDictionary,
    total: &mut usize,
) -> Result<DataDictionary, ErrorLoadDictionaries> {
    let project_data =
        DataDictionary::load_data(file_path).map_err(|cause| ErrorLoadDictionaries::Load {
            source_object,
            cause,
        })?;
    let sequence_length = project_data.length_bytes();
    if sequence_length > MAX_TOTAL_BYTES - *total {
        return Err(ErrorLoadDictionaries::LimitTotal { source_object });
    }
    *total += sequence_length;
    Ok(project_data)
}

fn code_configuration(error: ErrorConfigurationDictionaries) -> CodeErrorLoadDictionaries {
    match error {
        ErrorConfigurationDictionaries::TooManyProfiles => {
            CodeErrorLoadDictionaries::TooManyProfiles
        }
        ErrorConfigurationDictionaries::KeyDuplicate => CodeErrorLoadDictionaries::KeyDuplicate,
    }
}

fn code_file(error: &ErrorLoadDictionary) -> CodeErrorLoadDictionaries {
    match error {
        ErrorLoadDictionary::Io(_) => CodeErrorLoadDictionaries::Io,
        ErrorLoadDictionary::Utf8 => CodeErrorLoadDictionaries::Utf8,
        ErrorLoadDictionary::LimitFile => CodeErrorLoadDictionaries::LimitFile,
        ErrorLoadDictionary::LimitEntries => CodeErrorLoadDictionaries::LimitEntries,
        ErrorLoadDictionary::LineInvalidates { .. } => CodeErrorLoadDictionaries::LineInvalidates,
        ErrorLoadDictionary::Reserve(_) => CodeErrorLoadDictionaries::Reserve,
    }
}

#[cfg(test)]
#[path = "dictionaries_load/test_suite.rs"]
mod test_suite;
