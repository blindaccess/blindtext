//! pipewire, alsa, anillo y mezcla.

#![forbid(unsafe_code)]

mod audio_stream;
#[cfg(any(target_os = "linux", test))]
mod graph_route;
mod mix;
mod mono_fade;
mod processor_mixing;
pub use audio_stream::{
    ControlAudio, CutsAudio, ErrorStreamAudio, MarkAudio, PolicyCallback, ProcessorAudio,
    ProducerAudio, Scheduling, SummaryAudio, create_stream_audio,
};
pub use mix::{ChannelMix, ErrorMix, FadeCutoff, blend, mix_mono};

pub use processor_mixing::{ErrorProcessorMix, ProcessorMix, SummaryMix};

#[cfg(target_os = "linux")]
pub use graph_route::{OutputRoute, RouteProbe};

#[cfg(target_os = "linux")]
mod direct;
#[cfg(target_os = "linux")]
pub use direct::{DirectOutput, DirectOutputError};

#[cfg(target_os = "linux")]
mod recovery;
#[cfg(target_os = "linux")]
pub use recovery::{
    ErrorRecovery, OutputRecoverable, PolicyRecovery, StateRecovery, UpdateRecovery, allows_retry,
    needs_direct_output,
};

mod sounds;
pub use sounds::{
    BenchmarkSounds, ErrorSounds, SOUND_CAPITAL, SOUND_PROGRESS_HIGH, SOUND_PROGRESS_LOW,
    SOUND_PROGRESS_MIDDLE, SOUND_SPELLING, SOUND_WEB_FOCUS, SOUND_WEB_NAVIGATION,
};
