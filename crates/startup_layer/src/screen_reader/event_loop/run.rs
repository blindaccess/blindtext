//! Run the core loop under the current reader session.

use std::error::Error;
use std::fmt::Write as _;

use infrastructure_wayland::coexistence::{ReaderControlAction, Watcher};

use super::{Coexistence, ReaderLoop};
use crate::screen_reader::audio_run::AudioRun;
use crate::screen_reader::session::{ReaderSession, SessionEnd};
use application_layer::waiting_speech::Scope;

impl ReaderLoop {
    // Drive speech and events until the session asks to stop or reload.
    pub(in crate::screen_reader) fn run_command(
        &mut self,
        upper_bound: Option<u32>,
        session: &mut ReaderSession,
        audio: &mut AudioRun,
    ) -> Result<SessionEnd, Box<dyn Error>> {
        loop {
            if let Some(end) = self.poll_session(upper_bound, session, audio)? {
                return Ok(end);
            }
            self.handle_sources()?;
            audio.follow(self.voice.expects_sound())?;
            let advance = self.voice.move_ahead()?;
            self.note_first_pcm(advance);
            if self.voice.take_lost_setting() {
                let notice = messages::voices::setting_lost(self.voice.language());
                self.queue_notice(Scope::Reader, notice)?;
            }
            self.advance_say_all(advance.order)?;
            if advance.advanced {
                self.wait_period.on_progress();
            } else {
                self.sleep_thread(upper_bound);
            }
        }
    }

    // Check lifecycle events, completed speech and pending control calls.
    fn poll_session(
        &mut self,
        upper_bound: Option<u32>,
        session: &mut ReaderSession,
        audio: &mut AudioRun,
    ) -> Result<Option<SessionEnd>, Box<dyn Error>> {
        let end = session
            .receive()?
            .or_else(|| self.should_stop(upper_bound).then_some(SessionEnd::Stop))
            .or_else(|| self.commands.voice.saved.then_some(SessionEnd::VoiceChosen));
        if end.is_some() {
            return Ok(end);
        }
        let status = audio.check_state();
        if self.output_finished(status.is_ok()) {
            return Ok(Some(SessionEnd::Stop));
        }
        let status = status?;
        session.check_service(status.connected)?;
        if status.bluetooth {
            let notice = messages::screen_reader::bluetooth_audio_notice(self.voice.language());
            self.queue_notice(Scope::Reader, notice)?;
        }
        self.announce_audio_priority()?;
        self.announce_found_notices()?;
        self.handle_control()
    }

    // Stop on replacement before processing any more application events.
    fn should_stop(&mut self, upper_bound: Option<u32>) -> bool {
        self.coexistence
            .as_ref()
            .is_some_and(Coexistence::reader_replaced)
            || self.fulfilled(upper_bound)
    }

    // Apply one session control request on the reader thread.
    fn handle_control(&mut self) -> Result<Option<SessionEnd>, Box<dyn Error>> {
        let action = self
            .coexistence
            .as_mut()
            .and_then(Coexistence::watcher)
            .and_then(Watcher::next_control);
        match action {
            Some(ReaderControlAction::Quit) => Ok(Some(SessionEnd::Stop)),
            Some(ReaderControlAction::ReloadPreferences) => Ok(Some(SessionEnd::Reload)),
            Some(ReaderControlAction::Present(message)) => {
                let cause = self.origin_state.of_source(self.indicator.now_ns());
                self.phrase.clear();
                let _ = self.phrase.write_str(message.as_str());
                self.say_response_command(cause)?;
                Ok(None)
            }
            None => Ok(None),
        }
    }
}
