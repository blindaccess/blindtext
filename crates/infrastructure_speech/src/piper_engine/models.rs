//! The files of the Daniela voice and how to run them.

use std::num::NonZeroU8;
use std::path::PathBuf;

use ffi_rubberband::EngineRubberband;

use super::{AcceleratorDaniela, THREADS_PER_OMISSION};

/// Whether the library that shortens Daniela's audio is installed.
#[must_use]
pub fn can_shorten_daniela() -> bool {
    EngineRubberband::prepare(22_050, 1.0, 0.9).is_ok()
}

/// Daniela's paths and the inference threads.
#[derive(Clone, Debug)]
pub struct ModelsDaniela {
    pub library: PathBuf,
    pub json: PathBuf,
    pub serializer: PathBuf,
    pub message_decoder: PathBuf,
    /// Intra-operator threads for ONNX; zero uses [`HILOS_POR_OMISION`].
    pub threads: u8,
    /// Percentage of Daniela's fundamental frequency.
    pub tone: domain::DanielaPitch,
    /// ONNX synthesis speed.
    pub speed: domain::DanielaSpeed,
    /// Temporal duration of the PCM.
    pub duration: domain::DanielaDuration,
    /// Requested accelerator. Without one, the CPU provider of ONNX Runtime does the work.
    pub accelerator: Option<AcceleratorDaniela>,
}

impl ModelsDaniela {
    /// The threads requested from ONNX, bounded to a reasonable value.
    pub(super) fn threads(&self) -> NonZeroU8 {
        NonZeroU8::new(self.threads)
            .or_else(|| NonZeroU8::new(THREADS_PER_OMISSION))
            .unwrap_or(NonZeroU8::MIN)
    }
}
