//! evdev and uinput.

#![forbid(unsafe_code)]

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod reinjection;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
pub use reinjection::{
    ErrorReinjection, PolicyReinjection, ProgressReinjection, ReinjectorKeyboard,
};

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod passive_cutoff;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
pub use passive_cutoff::{
    CauseEndPassive, ConfigurationCutoffPassive, ErrorConfigurationCutoffPassive,
    ErrorOpeningCutoffPassive, ReaderPassiveCutoff, ReportCutoffPassive, StateAttentionPassive,
};

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod keyboard_detection;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
pub use keyboard_detection::{
    CauseErrorMonitorKeyboards, CauseProblemKeyboard, ErrorMonitorKeyboards, IdentifierKeyboard,
    KeyboardDetected, MAX_ENTRIES_EXPLORED, MAX_KEYBOARDS_DETECTED, MonitorKeyboards,
    ProblemDetectionKeyboards, ReportDetectionKeyboards, StateExplorationKeyboards,
    ValidityKeyboard, read_keyboard_locks,
};

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod xkb_distribution;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
pub use xkb_distribution::{ErrorDistribution, GenerationDistribution, TranslatorDistribution};

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod keyboard_set;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
pub use keyboard_set::{ErrorKeyboardSet, KeyChange, KeyboardSet};
