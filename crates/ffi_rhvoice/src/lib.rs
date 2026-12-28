//! C API of `RHVoice`. The engine and its callbacks live in the voice worker.

#![allow(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(target_os = "linux")]
mod abi;
#[cfg(target_os = "linux")]
mod engine;
#[cfg(target_os = "linux")]
pub use engine::{EngineRhvoice, ErrorRhvoice, RequestRhvoice};
