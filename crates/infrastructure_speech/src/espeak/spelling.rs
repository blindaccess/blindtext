//! Single admission of a complete text to spell out in the worker.

use domain::{Priority, SpellingMode};

use super::{ErrorEngineSpeech, Espeak, ModeSynthesis};

/// Admits the whole spelling under a single identity, epoch and queue position. It does not
/// allocate memory or call eSpeak; it walks Unicode scalars in the worker. The phonetic mode uses
/// the validated alphabet and keeps any character outside the table. An empty text keeps the voice
/// semantics: it ends with no samples.
///
/// # Errors
/// Returns the validation, capacity, priority and `Espeak` state errors. A rejection does not
/// change the cut or the accepted identifiers.
pub fn start_spelling(
    engine: &mut Espeak,
    spoken_text: &str,
    precedence: Priority,
    operation_mode: SpellingMode,
) -> Result<(), ErrorEngineSpeech> {
    engine.admit(
        spoken_text,
        precedence,
        ModeSynthesis::Spelling(operation_mode),
    )
}
