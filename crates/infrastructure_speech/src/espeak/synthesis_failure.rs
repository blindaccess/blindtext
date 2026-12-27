//! The synthesis failure that the eSpeak worker leaves for the frontend.

use std::sync::{Arc, OnceLock};

use ffi_espeak::ErrorEspeak;

/// Shared C source without allocating when reading the error from the frontend.
#[derive(Debug, Clone)]
pub struct FailureSynthesis(pub(super) Arc<OnceLock<ErrorEspeak>>);

impl std::fmt::Display for FailureSynthesis {
    fn fmt(&self, output_result: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output_result.write_str("voz.sintesis")
    }
}

impl std::error::Error for FailureSynthesis {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.0
            .get()
            .map(|error| error as &(dyn std::error::Error + 'static))
    }
}
