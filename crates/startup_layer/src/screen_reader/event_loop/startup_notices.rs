//! Speaks what the user must know right after the reader starts.

use infrastructure_speech::ErrorEngineSpeech;

use messages::screen_reader::ReaderAnnouncement;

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
        if self.counters.input_failed != 0 && launch != ReaderLaunch::Diagnostic {
            let notice = self.missing_shortcuts();
            self.queue_notice(notice)?;
            self.journal.note(0, notice);
        }
        if self.journal.recording() {
            let notice = messages::diagnostics::recording_notice(self.voice.language());
            self.queue_notice(notice)?;
        }
        // Offer a browser restart only after enabling accessibility.
        if self
            .live
            .initial_activation
            .is_some_and(|activation| activation.was_written)
            && infrastructure_system::chromium_running()
        {
            let notice = messages::web::browser_restart(self.voice.language());
            self.queue_notice(notice)?;
            self.journal.note(0, notice);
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
        self.queue_notice(notice)?;
        self.journal.note(0, notice);
        Ok(())
    }

    // Tell that Daniela left her device, because her voice becomes slower from then on.
    pub(super) fn announce_device_left(&mut self) -> Outcome {
        if !take_device_left() {
            return Ok(());
        }
        let notice = messages::screen_reader::daniela_device_failed(self.voice.language());
        eprintln!("{notice}");
        self.queue_notice(notice)?;
        self.journal.note(0, notice);
        Ok(())
    }

    // Queue a notice of the reader; a full queue drops the notice instead of ending the reader.
    pub(super) fn queue_notice(&mut self, notice: &str) -> Outcome {
        match self.voice.keep_going(notice) {
            Err(ErrorEngineSpeech::QueueFull) => self.counters.rejections_queue += 1,
            outcome => outcome?,
        }
        Ok(())
    }
}
