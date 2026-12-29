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

/// Where the two graphs of a voice are.
#[derive(Clone, Debug)]
pub enum PartsModel {
    /// Already split, as the package of Daniela brings them.
    Split { encoder: PathBuf, decoder: PathBuf },
    /// The file as Piper publishes it, with the speaker that is wanted if it has several.
    Whole {
        model: PathBuf,
        speaker: Option<i64>,
    },
}

/// The card of a voice, which says how its phonemes become numbers.
#[derive(Clone, Debug)]
pub enum CardVoice {
    Path(PathBuf),
    /// Already read by whoever chose the language of the phonemes, which has to be of the same card.
    Contents(Vec<u8>),
}

impl From<PathBuf> for CardVoice {
    fn from(path: PathBuf) -> Self {
        Self::Path(path)
    }
}

/// Daniela's paths and the inference threads.
#[derive(Clone, Debug)]
pub struct ModelsDaniela {
    pub library: PathBuf,
    pub json: CardVoice,
    pub parts: PartsModel,
    /// Intra-operator threads for ONNX; zero uses [`THREADS_PER_OMISSION`].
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
