//! What the reader's run reports to whoever composes it: on starting and on closing.
//!
//! The real reader prints nothing: it uses [`HookReader`], which only says "Lector activo". The
//! diagnostic uses its own hook to print the lines and the report on closing.

use application_layer::voice_port::VoiceOutput;
use std::borrow::Cow;
use std::time::Instant;

use concurrency::ReaderMarks;
use ffi_pipewire::{ErrorStream, TimeOutput};
use infrastructure_atspi::access_path::SummaryDeregistration;
use infrastructure_atspi::service::ErrorAtspi;
use infrastructure_audio::CutsAudio;
use messages::{
    language::SessionLanguage,
    screen_reader::{MissingVoice, ReaderAnnouncement},
};

use super::Outcome;
use super::affinity::SchedulingApplied;
use super::policy::PolicyCallback;
use infrastructure_voice_output::SnapshotAudio;
use reader_loop::event_loop::{Counters, SamplesWake};
use reader_loop::journal::Log;

/// Everything the hook receives on closing: what was said, the marks, the counts, the audio, and
/// what the bus replied on deregistering.
pub struct ShutdownData<'a, 'b, 'l> {
    pub journal: &'a Log,
    pub wakeups: &'a SamplesWake,
    pub counters: Counters,
    pub readers: &'b mut [&'l mut ReaderMarks],
    pub audio: ShutdownAudio,
    pub unregistration: Result<SummaryDeregistration, ErrorAtspi>,
}

/// The audio counts on closing and their time, queried before closing the flow.
pub struct ShutdownAudio {
    pub counted: SnapshotAudio,
    pub cuts: CutsAudio,
    pub policy: Option<PolicyCallback>,
    pub requested_entry: (u32, u32),
    pub time_elapsed: Result<TimeOutput, ErrorStream>,
}

// Preserve the startup notices until a recovery attempt finishes.
pub(super) struct StartupGreeting {
    pub recover_first: bool,
    pub scheduling: SchedulingApplied,
    pub policy: Option<PolicyCallback>,
    /// What is said when somebody else has the keyboard.
    pub keyboard_foreign: Option<ReaderAnnouncement>,
    pub notice_speech: Option<MissingVoice>,
    pub language: SessionLanguage,
}

impl StartupGreeting {
    // Deliver the ordinary startup greeting.
    pub(super) fn greet(&self, hook: &mut dyn Hook, voice: &mut dyn VoiceOutput) -> Outcome {
        hook.begin_state(
            (voice, self.language),
            self.scheduling,
            self.policy,
            self.keyboard_foreign,
            self.notice_speech,
        )
    }
}

/// The reader run's notices.
pub trait Hook {
    // Keep diagnostic startup output and warnings ahead of focus recovery.
    fn allows_focus_recovery(&self) -> bool {
        false
    }

    /// When the reader is mounted, with the audio running and its policy: here "Lector activo" is
    /// said, before discovering the bus applications.
    ///
    /// # Errors
    /// Fails the writing of whoever prints, or the voice speaking.
    fn begin_state(
        &mut self,
        voice: (&mut dyn VoiceOutput, SessionLanguage),
        scheduling: SchedulingApplied,
        policy: Option<PolicyCallback>,
        keyboard_foreign: Option<ReaderAnnouncement>,
        notice_speech: Option<MissingVoice>,
    ) -> Outcome;

    /// On closing, with everything closed except the bus: what was said, the marks, the counts and
    /// the audio.
    ///
    /// # Errors
    /// Fails the writing of whoever prints.
    fn shut(&mut self, project_data: ShutdownData<'_, '_, '_>) -> Outcome;
}

/// The real reader's hook: says "Lector activo" on starting (with the preferences file notice if
/// there is one) and prints nothing.
pub struct HookReader {
    pub greeting_state: super::Greeting,
    /// What was said about the voice at startup and when, for the record of the tests.
    pub about_voice: Option<(Instant, String)>,
}

impl Hook for HookReader {
    // Keep the invalid-configuration warning when preferences need attention.
    fn allows_focus_recovery(&self) -> bool {
        self.greeting_state == super::Greeting::Normal
    }

    fn begin_state(
        &mut self,
        (voice, language): (&mut dyn VoiceOutput, SessionLanguage),
        _scheduling: SchedulingApplied,
        _policy: Option<PolicyCallback>,
        keyboard_foreign: Option<ReaderAnnouncement>,
        notice_speech: Option<MissingVoice>,
    ) -> Outcome {
        // f08.002: if another reader has the keyboard monitor, instead of the greeting it announces
        // how to recover it; the rest of the message (silence, restart) is said by the same phrase.
        let usual = |announcement: ReaderAnnouncement| Cow::from(announcement.text(language));
        let phrase = match (keyboard_foreign, notice_speech, self.greeting_state) {
            (Some(holder), _, _) => usual(holder),
            (None, Some(missing), _) => missing.notice(language),
            (None, None, super::Greeting::Normal) => usual(ReaderAnnouncement::Active),
            (None, None, super::Greeting::VoiceChosen(chosen)) => {
                messages::voices::chosen(&chosen, language).into()
            }
            (None, None, super::Greeting::VoiceTooSlow(chosen)) => {
                messages::voices::too_slow(&chosen, language).into()
            }
            (None, None, super::Greeting::WithNoticeOfConfiguration) => {
                usual(ReaderAnnouncement::InvalidConfiguration)
            }
        };
        voice.say(&phrase)?;
        if let Cow::Owned(phrase) = phrase {
            self.about_voice = Some((Instant::now(), phrase));
        }
        // f08.002: with the keyboard in another reader's hands, blindtext stays quiet: if it spoke,
        // the user would hear the same thing twice. The voice has already said the notice and
        // nothing else is queued.
        if keyboard_foreign.is_some() {
            voice.mute_audio();
        }
        Ok(())
    }

    fn shut(&mut self, project_data: ShutdownData<'_, '_, '_>) -> Outcome {
        // f11.021 test: with `BLINDTEXT_REGISTRAR_DICHOS` set, what was said is dumped to that
        // file, one line per phrase with its cause; off by default. Another file beside it has the
        // monotonic time of each phrase, to compare it with the steps of the test.
        if let Some(file_path) = std::env::var_os("BLINDTEXT_REGISTRAR_DICHOS") {
            use std::io::Write as _;
            let mut spoken = Vec::new();
            let mut times = Vec::new();
            let (now, now_ns) = (Instant::now(), ffi_linux::monotonic_micros() * 1_000);
            let ns_of = |at: Instant| {
                let before = now.saturating_duration_since(at).as_nanos();
                now_ns - i128::try_from(before).unwrap_or(0)
            };
            if let Some((at, phrase)) = &self.about_voice {
                writeln!(spoken, "0\t{phrase}")?;
                writeln!(times, "{}\t{phrase}", ns_of(*at))?;
            }
            for declared_value in project_data.journal.spoken() {
                writeln!(
                    spoken,
                    "{}\t{}",
                    declared_value.cause, declared_value.phrase
                )?;
                writeln!(
                    times,
                    "{}\t{}",
                    ns_of(declared_value.at),
                    declared_value.phrase
                )?;
            }
            // Whatever is in its place, the end of the reader never waits for it.
            ffi_linux::replace_private(std::path::Path::new(&file_path), &spoken)?;
            let mut beside = file_path;
            beside.push(".times");
            ffi_linux::replace_private(std::path::Path::new(&beside), &times)?;
        }
        Ok(())
    }
}
