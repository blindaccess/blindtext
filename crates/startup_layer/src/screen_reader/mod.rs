//! The reader: the core's loop, the voice, the audio and the input, in one place.
//!
//! Here lives what the real reader (f11.001) and `blindtext diagnostico hablar-foco` share: the
//! loop that decides what is said, the voice and audio mounting, the input that cuts, the two
//! times, the wait policy, the retry, the overload, the affinity, the first-frame marks and the
//! prewarm. The diagnostic only adds printing what was said, the marks and the counts; the real
//! reader prints nothing and says "Lector activo" on startup.
//!
//! Latency marks are always on (they cost about 2 ns) and the diagnostic reads them on closing; the
//! real reader leaves them in their ring.

use std::error::Error;

pub mod configuration;

// CPU choice is tested on any system; pinning it is Linux-only.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod affinity;
#[cfg(target_os = "linux")]
mod frame_state;
// The two-time state machine is tested on any system; the loop that uses it is Linux-only.
#[cfg(target_os = "linux")]
mod input_entry;
#[cfg(target_os = "linux")]
mod receiver;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod two_times;
// The origin of the causes is tested on any system; the loop that uses it is Linux-only.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod origin_state;
// The voice's pending text is also tested on any system.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod retry;
// The overload threshold is tested on any system.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod overload;
#[cfg(target_os = "linux")]
mod speech_output;

// What the diagnostic needs to name when printing and when implementing its hook.
#[cfg(target_os = "linux")]
pub(crate) mod audio_counters;
#[cfg(target_os = "linux")]
mod audio_run;
#[cfg(target_os = "linux")]
pub(crate) mod continuation_stages;
#[cfg(target_os = "linux")]
pub(crate) mod cut_stages;
#[cfg(target_os = "linux")]
pub(crate) mod echo_stages;
#[cfg(target_os = "linux")]
pub(crate) mod event_loop;
#[cfg(target_os = "linux")]
pub mod execution;
#[cfg(target_os = "linux")]
pub mod hook_callback;
#[cfg(target_os = "linux")]
pub(crate) mod journal;
#[cfg(target_os = "linux")]
pub(crate) mod stages;
#[cfg(target_os = "linux")]
pub(crate) mod text_stages;
#[cfg(target_os = "linux")]
pub(crate) mod voice_stages;
// The adapter of the `RegistroLatencia` port over the mark ring.
#[cfg(target_os = "linux")]
mod assembly;
#[cfg(target_os = "linux")]
mod output_rest;
#[cfg(target_os = "linux")]
mod own_keyboard;
#[cfg(target_os = "linux")]
mod performance_cpus;
#[cfg(target_os = "linux")]
mod playback;
#[cfg(target_os = "linux")]
pub mod policy;
#[cfg(target_os = "linux")]
pub(crate) mod registration;
#[cfg(target_os = "linux")]
mod thread_priority;
// Set up the session bus watcher before mounting the reader.
#[cfg(target_os = "linux")]
mod reader_start;
// Supervise signals and systemd notifications on the reader thread.
#[cfg(target_os = "linux")]
mod session;
// Share opt-in startup marks between the reader and the audio callback.
#[cfg(target_os = "linux")]
mod startup_trace;

/// What a run returns.
pub type Outcome = Result<(), Box<dyn Error>>;

#[cfg(target_os = "linux")]
pub(crate) use affinity::SchedulingApplied;
#[cfg(target_os = "linux")]
pub(crate) use journal::Log;
#[cfg(target_os = "linux")]
pub(crate) use speech_output::SpeechOutput;

/// Whether the user has chosen the voice with the key while this reader was running. The choice is
/// in the preferences, and it is newer than the options of the first start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceKey {
    /// The voice has not been changed.
    Unused,
    /// The reader starts again because of it, so the new voice says its name.
    Now,
    /// It was used in an earlier start of this reader.
    Before,
}

impl VoiceKey {
    const VARIABLE: &str = "BLINDTEXT_VOICE_CHOSEN";
    const NOW: &str = "now";

    /// What the earlier start of this reader left for this one.
    #[must_use]
    pub fn of_environment() -> Self {
        Self::of_value(std::env::var_os(Self::VARIABLE).as_deref())
    }

    fn of_value(value: Option<&std::ffi::OsStr>) -> Self {
        match value {
            None => Self::Unused,
            Some(value) if value == Self::NOW => Self::Now,
            Some(_) => Self::Before,
        }
    }

    // What the next start has to know.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    fn for_next(self, is_choice: bool) -> Option<&'static str> {
        match self {
            _ if is_choice => Some(Self::NOW),
            Self::Unused => None,
            Self::Now | Self::Before => Some("before"),
        }
    }
}

/// The first thing the real reader says on startup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Greeting {
    /// «Lector activo».
    Normal,
    /// The name of the voice that the user has just chosen, said by it.
    VoiceChosen(domain::ReaderVoice),
    /// The same, when at the speed of the reader eSpeak speaks in the place of that voice.
    VoiceTooSlow(domain::ReaderVoice),
    /// "Lector activo" and that the preferences file has something that could not be used.
    WithNoticeOfConfiguration,
}

/// Run the reader until shutdown, reloading service preferences on request.
///
/// # Errors
/// Outside Linux, always: the reader still needs Linux.
pub fn execute(
    language: messages::language::SessionLanguage,
    replace: bool,
    preferences: impl FnOnce() -> (configuration::ReaderConfig, Greeting),
) -> Outcome {
    #[cfg(target_os = "linux")]
    {
        let manager = infrastructure_system::SystemdNotify::connect()?;
        let mut session = session::ReaderSession::new(manager)?;
        let (config, greeting_state) = preferences();
        let mut hook = hook_callback::HookReader {
            greeting_state,
            about_voice: None,
        };
        let launch = if replace {
            reader_start::ReaderLaunch::Replace
        } else {
            reader_start::ReaderLaunch::Standard
        };
        match execution::run_session(&config, language, &mut hook, &mut session, launch)? {
            session::SessionEnd::Stop => Ok(()),
            end @ (session::SessionEnd::Reload | session::SessionEnd::VoiceChosen) => {
                Err(session.reload(end).into())
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        // Outside Linux the configuration is not used: the reader still needs Linux.
        let _ = (preferences(), language, replace);
        Err(crate::diagnostics::texts::ONLY_LINUX.into())
    }
}

#[cfg(test)]
mod test_suite {
    use super::VoiceKey;

    // After the key, no later start goes back to the voice of the options.
    #[test]
    fn the_choice_of_the_key_outlives_a_reload() {
        assert_eq!(VoiceKey::of_value(None), VoiceKey::Unused);
        assert_eq!(VoiceKey::Unused.for_next(false), None);
        let next = |key: VoiceKey, is_choice| {
            VoiceKey::of_value(key.for_next(is_choice).map(std::ffi::OsStr::new))
        };
        for key in [VoiceKey::Unused, VoiceKey::Now, VoiceKey::Before] {
            assert_eq!(next(key, true), VoiceKey::Now);
        }
        for key in [VoiceKey::Now, VoiceKey::Before] {
            assert_eq!(next(key, false), VoiceKey::Before);
        }
    }
}
