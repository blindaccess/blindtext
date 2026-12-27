//! Optional loading of pipewire and lifecycle of the thread loop.
//!
//! Loading does not prove that a server exists. The library remains loaded and initialized until
//! the process ends; this crate does not call `pw_deinit`. No other pipewire user in the process
//! may deinitialize it while used here. Creating and destroying loops belongs to configuration, not
//! to the audio callback.

#![allow(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]

use std::sync::Arc;

/// Failure to load the library or its required symbols.
#[derive(Debug, Clone, thiserror::Error)]
pub enum ErrorLoad {
    #[error("pipewire.plataforma_no_compatible")]
    PlatformNoCompatible,
    #[error("pipewire.biblioteca_no_disponible")]
    LibraryCollection(#[source] Arc<libloading::Error>),
    #[error("pipewire.simbolo_no_disponible")]
    Symbol(#[source] Arc<libloading::Error>),
}

/// Failure to create or start the loop.
#[derive(Debug, thiserror::Error)]
pub enum ErrorLoop {
    #[error("pipewire.creacion_lazo")]
    Creation(#[source] std::io::Error),
    #[error("pipewire.inicio_lazo: {0}")]
    Start(i32),
}

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{
    ConfigurationOutput, ErrorCreationOutput, ErrorStream, FailureOutput, LibraryPipewire,
    LoopThread, ProcessAudio, StateOutput, StreamOutput, TimeOutput,
};

#[cfg(not(target_os = "linux"))]
mod other_platform {
    use super::ErrorLoad;

    /// Facade to report that pipewire is not available on this platform.
    #[derive(Clone, Copy)]
    pub struct LibraryPipewire;

    impl LibraryPipewire {
        /// # Errors
        /// Always returns unsupported platform.
        pub fn load_data() -> Result<Self, ErrorLoad> {
            Err(ErrorLoad::PlatformNoCompatible)
        }
    }
}
#[cfg(not(target_os = "linux"))]
pub use other_platform::LibraryPipewire;
