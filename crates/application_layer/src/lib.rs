//! Use cases per flow and ports as traits.

#![forbid(unsafe_code)]

mod cases;
mod ports;
mod settings;

pub use cases::{
    ChangePresentation, CutSpeech, ErrorCutoff, PresentFocusChange, PresentWindowChange,
    PresentationError, ResultChange, ResultPresentation,
};
pub use ports::*;
pub use settings::{BackupSettings, FailedPreparation, ResultRestoration, SettingsAccessibility};

mod learning;
mod text_bounded;
pub use learning::{KeyboardHelpError, LearningAnnouncement, PresentHelpKeyboard};
