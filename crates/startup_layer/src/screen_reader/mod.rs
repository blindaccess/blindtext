//! The reader: the core's loop, the voice, the audio and the input, in one place.
//!
//! Here lives what the real reader (f11.001) and `blindtext diagnostics speak-focus` share: the
//! loop that decides what is said, the voice and audio mounting, the input that cuts, the two
//! times, the wait policy, the retry, the overload, the affinity, the first-frame marks and the
//! prewarm. The diagnostic only adds printing what was said, the marks and the counts; the real
//! reader prints nothing and says "Lector activo" on startup.
//!
//! Latency marks are always on (they cost about 2 ns) and the diagnostic reads them on closing; the
//! real reader leaves them in their ring.

pub mod configuration;

// CPU choice is tested on any system; pinning it is Linux-only.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod affinity;

#[cfg(target_os = "linux")]
pub mod execution;
#[cfg(target_os = "linux")]
pub mod hook_callback;
// What the loop asks of this computer.
#[cfg(target_os = "linux")]
mod host;
// The adapter of the `RecordLatency` port over the mark ring.
#[cfg(target_os = "linux")]
mod assembly;
#[cfg(target_os = "linux")]
mod performance_cpus;
#[cfg(target_os = "linux")]
pub mod policy;
// The keyboard that cuts the voice, and how it is opened again.
#[cfg(target_os = "linux")]
mod keyboard;
#[cfg(target_os = "linux")]
mod session;
#[cfg(target_os = "linux")]
mod session_link;
#[cfg(target_os = "linux")]
mod startup_trace;
#[cfg(target_os = "linux")]
mod thread_priority;
// Set up the session bus watcher before mounting the reader.
#[cfg(target_os = "linux")]
mod reader_start;

pub use reader_loop::VoiceKey;

/// What a run returns. The program only prints the cause, whatever it is.
pub type Outcome = Result<(), Box<dyn std::error::Error>>;

#[cfg(target_os = "linux")]
pub(crate) use affinity::SchedulingApplied;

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
            reader_loop::surroundings::ReaderLaunch::Replace
        } else {
            reader_loop::surroundings::ReaderLaunch::Standard
        };
        match execution::run_session(&config, language, &mut hook, &mut session, launch)? {
            reader_loop::surroundings::SessionEnd::Stop => Ok(()),
            end @ (reader_loop::surroundings::SessionEnd::Reload
            | reader_loop::surroundings::SessionEnd::VoiceChosen) => {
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
