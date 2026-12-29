//! Minimum reader limits, with borrowed data and caller-owned storage.
//!
//! Fast-path operations do not block, reserve memory or write records: they consume the input
//! before returning or copy it into already reserved storage. A full queue is an explicit error,
//! never a wait. The contract does not impose threads.

use domain::Priority;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkSpeech {
    /// number of mono samples written at the beginning of the destination, at the frequency agreed
    /// in the composition. Never exceeds the length of the destination.
    pub samples: usize,
    pub completed_record: bool,
}

/// text acceptance is atomic; an error does not accept part of the announcement. The borrowed text
/// is not retained on return. `synthesize` produces a bounded chunk in the voice thread; it does
/// not belong to the input fast path nor to the audio path.
pub trait SpeechEngine {
    type Error;
    /// # Errors
    /// returns the adapter's error if it cannot complete the operation.
    fn launch(&mut self, spoken_text: &str, precedence: Priority) -> Result<(), Self::Error>;
    /// # Errors
    /// returns the adapter's error if it cannot complete the operation.
    fn synthesize(&mut self, destination: &mut [f32]) -> Result<ChunkSpeech, Self::Error>;
    /// also invalidates pending work. It is idempotent and on the fast path it reserves no memory,
    /// does not wait and does not block.
    /// # Errors
    /// returns the adapter's error if it cannot complete the operation.
    fn cancel(&mut self) -> Result<(), Self::Error>;
}

/// shared control that invalidates pending work without taking the producer. It reserves no memory
/// and takes no application locks; it does not wait for the producer. Each call represents a new
/// cut. The atomic advance may retry under concurrent controls; it does not guarantee a hard
/// deadline against the scheduler.
pub trait CutoffImmediate {
    type Error;
    /// # Errors
    /// returns the adapter's error if it cannot invalidate pending work.
    fn cut_off(&self) -> Result<(), Self::Error>;

    /// Records a key whose notice arrives after its own answer began; `true` keeps that speech.
    /// It has the limits of the cut and runs before it.
    fn keep_answer(&self) -> bool {
        false
    }
}

pub trait AudioOutput {
    type Error;
    /// accepts only the prefix that indicates the result; the rest is left to the caller. Mono
    /// samples use the frequency agreed when composing the adapters. An error accepts no samples.
    /// # Errors
    /// returns the adapter's error if it cannot complete the operation.
    fn author(&mut self, samples: &[f32]) -> Result<usize, Self::Error>;
    /// invalidates pending samples, at the latest in the next audio cycle. It is idempotent and
    /// does not wait for playback to finish.
    /// # Errors
    /// returns the adapter's error if it cannot complete the operation.
    fn cut_off(&mut self) -> Result<(), Self::Error>;
}

/// stores marks in preallocated storage; never writes a text record.
///
/// each mark carries the stage (a number that grows along the course of a cause), the cause (the
/// key or event that originated the phrase, so as not to mix concurrent announcements), and the
/// monotonic time in nanoseconds supplied by whoever marks. Marking does not fail, does not block
/// and does not reserve memory: if there is no room, the mark is discarded and the adapter counts
/// it as lost. It is used with generics in the hot path, never with `dyn`.
pub trait RecordLatency {
    fn stamp(&mut self, stage: u8, cause: u32, nanos: u64);
    /// number of marks discarded so far for lack of room.
    fn losses(&self) -> u64;
}

/// session settings failure; codes only, the text comes from `messages`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ErrorSettings {
    #[error("ajustes.no_disponible")]
    NoAvailable,
    #[error("ajustes.plazo")]
    Deadline,
    #[error("ajustes.fallo")]
    Failure,
    #[error("ajustes.valor_inesperado")]
    ValueUnexpected,
}

/// boolean keys of the session configuration (gsettings). Rare and blocking operation, with a
/// deadline: never on the fast path.
pub trait SettingsSession {
    /// # Errors
    /// returns the adapter's error if the key does not exist or cannot be read.
    fn read_from(&self, keycode: domain::KeySetting) -> Result<bool, ErrorSettings>;
    /// # Errors
    /// returns the adapter's error if it cannot be written.
    fn author(&self, keycode: domain::KeySetting, input_value: bool) -> Result<(), ErrorSettings>;
}

/// asks whether orca would start on its own when `screen-reader-enabled` becomes true.
pub trait AutostartOrca {
    fn orca_would_launch(&self) -> bool;
}
