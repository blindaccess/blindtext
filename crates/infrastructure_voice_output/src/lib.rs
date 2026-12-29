//! The voice end to end: it joins the engine that speaks with the output that sounds.
//!
//! It is what the loop knows as `VoiceOutput` and `SoundOutput`.

#![forbid(unsafe_code)]
#![cfg(target_os = "linux")]

mod audio_counters;
mod audio_run;
mod output_rest;
mod playback;
mod receiver;
mod speech_output;

pub use audio_counters::{CountersAudio, SnapshotAudio};
pub use audio_run::AudioRun;
pub use playback::Playback;
pub use receiver::{CutoffFrame, EachCall, MAXIMUM_FRAMES, ReceiverAudio};
pub use speech_output::{BLOCK_AUDIO, ClipOfKey, SpeechOutput};
