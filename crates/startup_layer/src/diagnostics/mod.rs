//! Commands `blindtext diagnostics ...`.

#[cfg(target_os = "linux")]
pub mod bus;
pub mod events;
pub mod latency;
pub mod navigation_target;
#[cfg(target_os = "linux")]
pub mod output_result;
pub mod settings;
pub mod speak_focus;
#[cfg(target_os = "linux")]
mod steps;
pub mod text_line;
pub mod texts;
pub mod tree;
