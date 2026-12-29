//! Use cases per flow and ports as traits.

#![forbid(unsafe_code)]

pub mod awaited_sound;
pub mod continuous_reading;
mod cutoff;
pub mod desktop_notices;
pub mod focus_confirmation;
pub mod focus_questions;
pub mod hidden_controls;
pub mod keyboard_port;
pub mod keyboard_retry;
mod learning;
pub mod live_regions;
pub mod marks;
pub mod navigation_keys;
pub mod overload;
pub mod pending_phrase;
mod ports;
pub mod prepared_windows;
pub mod progress_watch;
pub mod queries;
mod reader_host;
pub mod reader_keys;
pub mod selection_watch;
pub mod session_bus;
mod settings;
mod speech_refusal;
pub mod spoken_focus;
pub mod spoken_memory;
pub mod switcher_choice;
mod text_bounded;
pub mod text_edits;
pub mod two_times;
pub mod typed_letters;
pub mod voice_choice;
pub mod voice_port;
pub mod waiting_speech;
pub mod web_mode;

pub use cutoff::{CutSpeech, ErrorCutoff};
pub use learning::{KeyboardHelpError, LearningAnnouncement, PresentHelpKeyboard};
pub use ports::*;
pub use reader_host::{HostUnreadable, ReaderHost};
pub use settings::{BackupSettings, FailedPreparation, ResultRestoration, SettingsAccessibility};
pub use speech_refusal::SpeechRefusal;
