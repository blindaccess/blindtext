//! Keyboard monitor, pointer locator and portals.

#![forbid(unsafe_code)]

#[cfg(target_os = "linux")]
pub mod coexistence;
pub mod input_cutoff;
pub mod shortcuts;
#[cfg(target_os = "linux")]
pub mod thread_priority;
pub use input_cutoff::EventWithCutoff;
pub mod modifiers;
pub mod reader_grabs;
pub mod repetition;
pub mod shortcut_processor;
pub use shortcut_processor::{EventResolved, ProcessorShortcuts};
pub mod keyboard;
pub mod shortcut_table;

#[cfg(target_os = "linux")]
pub mod learning;
#[cfg(target_os = "linux")]
pub use learning::{
    CauseLearning, DecisionLearning, ErrorLearning, EventLearning, LearningKeyboard,
    ResultEventLearning, StateLearning,
};
#[cfg(target_os = "linux")]
mod capture;
#[cfg(target_os = "linux")]
mod chords;
#[cfg(target_os = "linux")]
mod exit_notice;
#[cfg(target_os = "linux")]
mod identity;
#[cfg(target_os = "linux")]
pub use capture::StateCaptureKeyboard;
#[cfg(target_os = "linux")]
pub use identity::ErrorIdentityCompositor;
#[cfg(target_os = "linux")]
mod monitor;
#[cfg(target_os = "linux")]
mod own_monitor;
#[cfg(target_os = "linux")]
pub use own_monitor::{ErrorOwnMonitor, InitialLocks, OwnMonitor, PhysicalKey, Source};
#[cfg(target_os = "linux")]
mod service;
#[cfg(target_os = "linux")]
mod state_snapshot;
#[cfg(target_os = "linux")]
pub use service::{
    ClientInput, ConfigurationServiceInput, DetailEndInput, EndServiceInput, ErrorStartInput,
    ErrorThreadInput, ReasonEndInput, StateInput, ThreadInput, start_service_input,
    start_service_input_with_repetition, start_service_input_with_shortcuts_exact,
};
#[cfg(target_os = "linux")]
mod pane;
#[cfg(target_os = "linux")]
mod update_response;
#[cfg(target_os = "linux")]
pub use monitor::{
    ChangeOwnerInline, ConfigurationMonitor, ErrorMonitorKeyboard, ErrorReceptionMonitor,
    ErrorRemoteMonitor, ErrorShutdownMonitor, MonitorKeyboard, NameUniqueInline,
    OperationControlKeyboard, ResultEventWithCutoff, StateControlKeyboard, StateShortcuts,
};
#[cfg(target_os = "linux")]
pub use state_snapshot::ErrorCapacityShortcuts;
#[cfg(target_os = "linux")]
pub use update_response::{ErrorRemoteShortcuts, ErrorUpdateShortcuts};
