//! `blindtext diagnostics speak-focus`: the walking skeleton (f11.028) with its measurement.
//!
//! the run is the reader's (`crate::lector`, f11.001): assembly, loop, voice and audio. what is
//! specific to the diagnostic is the output: the summary with the journal of what was said and the
//! raw marks, the counts, the audio report and the startup lines that the scripts wait for, all
//! printed by the hook from `execution`. the journal is state of the loop and lives in
//! `crate::lector`.
//!
//! the decision of what to say, the normalization and the languages belong to f11 and are still
//! pending; here only the path is measured. the design and its limits are in
//! `docs/mediciones/2026-11-16-esqueleto-andante.md`.

#[cfg(target_os = "linux")]
mod audio_report;
#[cfg(target_os = "linux")]
mod execution;
#[cfg(target_os = "linux")]
mod summary;

use std::error::Error;

use crate::order::SpeakFocusOptions;

type Outcome = Result<(), Box<dyn Error>>;

/// runs the command: the reader's run with the hook that prints.
///
/// # Errors
/// the setup fails (signals, voice, audio or accessibility bus), the voice or the audio dies during
/// the run, or the output write fails.
pub fn execute(options: &SpeakFocusOptions) -> Outcome {
    #[cfg(target_os = "linux")]
    {
        execution::execute(options)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = options;
        Err(crate::diagnostics::texts::ONLY_LINUX.into())
    }
}
