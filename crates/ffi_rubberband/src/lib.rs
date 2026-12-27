//! Mono binding to Rubber Band for real-time processing on Linux.
//!
//! Loading and preparation must be done off the audio path. Each instance keeps the library open
//! until its state is destroyed. The caller feeds the initial padding and discards the initial
//! delay reported by the engine.
#![allow(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{AvailableItems, EngineRubberband, ErrorRubberband, MAXIMUM_BLOCK};
