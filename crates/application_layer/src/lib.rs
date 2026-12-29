//! Use cases per flow and ports as traits.

#![forbid(unsafe_code)]

pub mod awaited_sound;
mod cases;
pub mod continuous_reading;
pub mod desktop_notices;
pub mod focus_confirmation;
pub mod focus_questions;
pub mod hidden_controls;
pub mod keyboard_retry;
mod learning;
pub mod live_regions;
pub mod navigation_keys;
pub mod overload;
pub mod pending_phrase;
mod ports;
pub mod prepared_windows;
pub mod progress_watch;
pub mod selection_watch;
mod settings;
pub mod spoken_focus;
pub mod spoken_memory;
pub mod switcher_choice;
mod text_bounded;
pub mod text_edits;
pub mod two_times;
pub mod typed_letters;
pub mod waiting_speech;
pub mod web_mode;

pub use cases::{
    ChangePresentation, CutSpeech, ErrorCutoff, PresentFocusChange, PresentWindowChange,
    PresentationError, ResultChange, ResultPresentation,
};
pub use learning::{KeyboardHelpError, LearningAnnouncement, PresentHelpKeyboard};
pub use ports::*;
pub use settings::{BackupSettings, FailedPreparation, ResultRestoration, SettingsAccessibility};
