//! Minimum reader limits, with borrowed data and caller-owned storage.
//!
//! Fast-path operations do not block, reserve memory or write records: they consume the input
//! before returning or copy it into already reserved storage. A full queue is an explicit error,
//! never a wait. The contract does not impose threads.

use domain::{AccessibleObject, ObjectId, OperatingMode, Priority, Profile, RangeText};
use std::time::Duration;

/// Changes already translated into the reader's vocabulary by the accessible adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventAccessible {
    ChangeOfFocus(Option<ObjectId>),
    ChangeOfWindow(Option<ObjectId>),
    ChangeOfContent(ObjectId),
    ObjectRemoved(ObjectId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionAccessible<'a> {
    pub item_index: u32,
    pub object_name: &'a str,
}

/// Queries the local mirror; unavailable data is `None`, with no blocking query. Text ranges use
/// the domain's character positions, never bytes. Tables are queried by zero-based row and column.
/// Actions keep the index announced by the object; the adapter checks its validity when running
/// them.
pub trait AccessibleSource {
    type Error;
    /// # Errors
    /// returns the adapter's error if it cannot complete the operation.
    fn next_event(&mut self) -> Result<Option<EventAccessible>, Self::Error>;
    /// # Errors
    /// returns the adapter's error if it cannot complete the operation.
    fn accessible_object(&self, id: ObjectId) -> Result<Option<AccessibleObject<'_>>, Self::Error>;
    /// # Errors
    /// returns the adapter's error if it cannot complete the operation.
    fn spoken_text(
        &self,
        id: ObjectId,
        range_extent: RangeText,
    ) -> Result<Option<&str>, Self::Error>;
    /// # Errors
    /// returns the adapter's error if it cannot query the cell.
    fn grid_cell(
        &self,
        table: ObjectId,
        row_entry: u32,
        table_column: u32,
    ) -> Result<Option<ObjectId>, Self::Error>;
    /// # Errors
    /// returns the adapter's error if it cannot complete the operation.
    fn actions(&self, id: ObjectId) -> Result<&[ActionAccessible<'_>], Self::Error>;
    /// # Errors
    /// returns the adapter's error if it cannot complete the operation.
    fn execute_action(&mut self, id: ObjectId, item_index: u32) -> Result<(), Self::Error>;
}

/// logical key name, independent of the code of a device or protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key<'a> {
    pub object_name: &'a str,
    pub modifiers: &'a [ModifierKey],
    pub pressed_key: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModifierKey {
    Control,
    Alt,
    Uppercase,
    Super,
}

pub trait InputKeyboard {
    type Error;
    /// # Errors
    /// returns the adapter's error if it cannot complete the operation.
    fn next_key(&mut self) -> Result<Option<Key<'_>>, Self::Error>;
    /// replaces the captures as a unit; an error keeps the previous ones.
    /// # Errors
    /// returns the adapter's error if it cannot complete the operation.
    fn capture_record(&mut self, keycaps: &[Key<'_>]) -> Result<(), Self::Error>;
    /// # Errors
    /// returns the adapter's error if it cannot complete the operation.
    fn set_mode(&mut self, operation_mode: OperatingMode) -> Result<(), Self::Error>;
}

pub trait LocatorPointer {
    type Error;
    /// queries the current position; the absence of an object is explicit.
    /// # Errors
    /// returns the adapter's error if it cannot complete the operation.
    fn object_under_pointer(&self) -> Result<Option<ObjectId>, Self::Error>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkSpeech {
    /// number of mono samples written at the beginning of the destination, at the frequency agreed
    /// in the composition. Never exceeds the length of the destination.
    pub samples: usize,
    pub completed_record: bool,
}

/// text acceptance is atomic; an error does not accept part of the announcement. The borrowed text
/// is not retained on return. `sintetizar` produces a bounded chunk in the voice thread; it does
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyBraille {
    pub points: u8,
    pub item_position: Option<u32>,
}

pub trait OutputBraille {
    type Error;
    /// replaces the whole line or returns an error without a partial update.
    /// # Errors
    /// returns the adapter's error if it cannot complete the operation.
    fn author(&mut self, cells: &[u8]) -> Result<(), Self::Error>;
    /// # Errors
    /// returns the adapter's error if it cannot complete the operation.
    fn next_key(&mut self) -> Result<Option<KeyBraille>, Self::Error>;
}

/// stable local identity during the selection session, without technology name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceInference(pub u32);

/// used when configuring the reader, outside the fast path.
pub trait SelectorDevice {
    type Error;
    /// # Errors
    /// returns the adapter's error if it cannot complete the operation.
    fn select_item(&mut self) -> Result<DeviceInference, Self::Error>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConversionMathematics {
    /// utf8 bytes written to the voice destination and cells written to the braille one.
    pub bytes_speech: usize,
    pub cells_braille: usize,
}

/// converts a mathml expression into utf8 text and braille cells. The result reports both lengths;
/// lack of capacity is an error, without truncating. The destinations are only publishable after a
/// successful result.
pub trait ConverterMathematics {
    type Error;
    /// # Errors
    /// returns the adapter's error if the expression is invalid or capacity is missing.
    fn transform(
        &mut self,
        expression: &str,
        voice: &mut [u8],
        braille: &mut [u8],
    ) -> Result<ConversionMathematics, Self::Error>;
}

/// configuration reading and writing, outside the fast path. Saving is atomic: an error keeps the
/// previous profile; reading lends memory owned by the store.
pub trait StoragePreferences {
    type Error;
    /// # Errors
    /// returns the adapter's error if it cannot complete the operation.
    fn read_from(&self, object_name: &str) -> Result<Option<Profile<'_>>, Self::Error>;
    /// # Errors
    /// returns the adapter's error if it cannot complete the operation.
    fn store_value(&mut self, user_profile: Profile<'_>) -> Result<(), Self::Error>;
}

/// time elapsed since a fixed session origin shared by the adapters.
pub trait ClockMonotonic {
    fn currently(&self) -> Duration;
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

/// session settings failure; codes only, the text comes from `mensajes`.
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
