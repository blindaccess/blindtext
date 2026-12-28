//! Speaks what the user must know right after the reader starts.

use infrastructure_speech::ErrorEngineSpeech;

use messages::screen_reader::ReaderAnnouncement;

use super::source_items::unsaid::Scope;
use super::{Coexistence, ReaderLoop};
use crate::screen_reader::{Outcome, assembly::take_device_left, reader_start::ReaderLaunch};

impl ReaderLoop {
    // Queue the warning after the greeting or recovered focus without interrupting it.
    pub(in crate::screen_reader) fn announce_startup_notices(
        &mut self,
        launch: ReaderLaunch,
    ) -> Outcome {
        if let Some(error) = self.live.session_failure.take() {
            let notice = messages::screen_reader::session_bus_failed(self.voice.language());
            eprintln!("{notice} {error}");
        }
        if self.counters.input_failed != 0 && wants_shortcuts(launch) {
            self.queue_notice(Scope::Keyboard, self.missing_shortcuts())?;
        }
        if self.journal.recording() {
            let notice = messages::diagnostics::recording_notice(self.voice.language());
            self.queue_notice(Scope::Reader, notice)?;
        }
        // Offer a browser restart only after enabling accessibility.
        if self
            .live
            .initial_activation
            .is_some_and(|activation| activation.was_written)
            && infrastructure_system::chromium_running()
        {
            let notice = messages::web::browser_restart(self.voice.language());
            self.queue_notice(Scope::Reader, notice)?;
        }
        Ok(())
    }

    // Tell that the audio has no real time, once the system has answered the request.
    pub(super) fn announce_audio_priority(&mut self) -> Outcome {
        let denied = self.coexistence.as_ref();
        if !denied.is_some_and(Coexistence::take_audio_denied) {
            return Ok(());
        }
        let notice = ReaderAnnouncement::AudioWithoutRealtime.text(self.voice.language());
        self.queue_notice(Scope::Reader, notice)
    }

    // Tell that Daniela left her device, because her voice becomes slower from then on.
    pub(super) fn announce_device_left(&mut self) -> Outcome {
        if !take_device_left() {
            return Ok(());
        }
        let notice = messages::screen_reader::daniela_device_failed(self.voice.language());
        eprintln!("{notice}");
        self.queue_notice(Scope::Reader, notice)
    }

    // Queue a notice of the reader, or keep it while there is no room or the last answer waits.
    pub(super) fn queue_notice(&mut self, scope: Scope, notice: &str) -> Outcome {
        if self.announcement.refused.is_some() {
            self.keep_unsaid_notice(scope, notice);
            return Ok(());
        }
        match self.voice.keep_going(notice) {
            Err(ErrorEngineSpeech::QueueFull) => self.keep_unsaid_notice(scope, notice),
            outcome => {
                outcome?;
                self.journal.note(0, notice);
            }
        }
        Ok(())
    }
}

// No login screen has the shortcuts, and there is nothing to do about it there.
fn wants_shortcuts(launch: ReaderLaunch) -> bool {
    let class = std::env::var_os("XDG_SESSION_CLASS");
    launch != ReaderLaunch::Diagnostic && class.is_none_or(|class| class != "greeter")
}
