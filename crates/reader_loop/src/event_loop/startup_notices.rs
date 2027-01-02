//! Speaks what the user must know right after the reader starts.

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use messages::screen_reader::ReaderAnnouncement;

use super::{Coexistence, ReaderLoop};
use crate::{Outcome, surroundings::ReaderLaunch};
use std::io::Write as _;

use application_layer::{ReaderHost, SpeechRefusal, waiting_speech::Scope};

/// A browser that was open before the accessibility, and the user does not know yet.
static BROWSER_OPEN: AtomicBool = AtomicBool::new(false);

impl ReaderLoop {
    /// Queue the warning after the greeting or recovered focus without interrupting it.
    ///
    /// # Errors
    /// The voice does not work.
    pub fn announce_startup_notices(&mut self, launch: ReaderLaunch) -> Outcome {
        if let Some(error) = self.desk.live.session_failure.take() {
            let notice = messages::screen_reader::session_bus_failed(self.desk.language);
            let _ = writeln!(std::io::stderr(), "{notice} {error}");
        }
        if self.counters.input_failed != 0 && wants_shortcuts(launch) {
            self.queue_notice(Scope::Keyboard, self.missing_shortcuts())?;
        }
        if self.journal.recording() {
            let notice = messages::diagnostics::recording_notice(self.desk.language);
            self.queue_notice(Scope::Reader, notice)?;
        }
        // Offer a browser restart only after enabling accessibility.
        if self
            .desk
            .live
            .initial_activation
            .is_some_and(|activation| activation.was_written)
        {
            look_for_browser(self.desk.host);
        }
        Ok(())
    }

    // Tell what other threads have found.
    pub(super) fn announce_found_notices(&mut self) -> Outcome {
        self.announce_device_left()?;
        self.announce_open_browser()
    }

    // Tell that a browser that was already open has to start again, once it was found.
    fn announce_open_browser(&mut self) -> Outcome {
        if !BROWSER_OPEN.swap(false, Ordering::Relaxed) {
            return Ok(());
        }
        let notice = messages::web::browser_restart(self.desk.language);
        self.queue_notice(Scope::Reader, notice)
    }

    // Tell that the audio has no real time, once the system has answered the request.
    pub(super) fn announce_audio_priority(&mut self) -> Outcome {
        let denied = self.coexistence.as_ref();
        if !denied.is_some_and(Coexistence::take_audio_denied) {
            return Ok(());
        }
        let notice = ReaderAnnouncement::AudioWithoutRealtime.text(self.desk.language);
        self.queue_notice(Scope::Reader, notice)
    }

    // Tell that Daniela left her device, because her voice becomes slower from then on.
    fn announce_device_left(&mut self) -> Outcome {
        if !self.desk.host.take_device_left() {
            return Ok(());
        }
        let notice = messages::screen_reader::daniela_device_failed(self.desk.language);
        // the voice tells it even when nobody can write it
        let _ = writeln!(std::io::stderr(), "{notice}");
        self.queue_notice(Scope::Reader, notice)
    }

    // Queue a notice of the reader, or keep it while there is no room or the last answer waits.
    pub(super) fn queue_notice(&mut self, scope: Scope, notice: &str) -> Outcome {
        if self.announcement.refused.is_some() {
            self.keep_unsaid_notice(scope, notice);
            return Ok(());
        }
        match self.voice.keep_going(notice) {
            Err(SpeechRefusal::NoRoom) => self.keep_unsaid_notice(scope, notice),
            outcome => {
                outcome?;
                self.journal.note(0, notice);
            }
        }
        Ok(())
    }
}

// Go over the processes apart: a busy computer takes its time, and the reader does not wait.
fn look_for_browser(host: &'static dyn ReaderHost) {
    let search = move || BROWSER_OPEN.store(host.has_open_browser(), Ordering::Relaxed);
    if let Err(error) = thread::Builder::new()
        .name("browser_search".into())
        .spawn(search)
    {
        let _ = writeln!(std::io::stderr(), "browser_search: {error}");
    }
}

// No login screen has the shortcuts, and there is nothing to do about it there.
fn wants_shortcuts(launch: ReaderLaunch) -> bool {
    let class = std::env::var_os("XDG_SESSION_CLASS");
    launch != ReaderLaunch::Diagnostic && class.is_none_or(|class| class != "greeter")
}
