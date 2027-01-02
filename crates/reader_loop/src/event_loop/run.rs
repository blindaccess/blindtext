//! Run the core loop under the current reader session.

use crate::LoopError;
use std::fmt::Write as _;

use application_layer::{
    session_bus::{SessionBus, SessionOrder},
    voice_port::SoundOutput,
    waiting_speech::Scope,
};

use super::{Coexistence, ReaderLoop};
use crate::surroundings::{Lifecycle, SessionEnd};

impl ReaderLoop {
    /// Drive speech and events until the session asks to stop or reload.
    ///
    /// # Errors
    /// A part of the reader does not work any more: the bus, the voice, the audio or the service manager.
    pub fn run_command(
        &mut self,
        upper_bound: Option<u32>,
        session: &mut dyn Lifecycle,
        audio: &mut dyn SoundOutput,
    ) -> Result<SessionEnd, LoopError> {
        self.accept_replacement();
        loop {
            if let Some(end) = self.poll_session(upper_bound, session, audio)? {
                return Ok(end);
            }
            self.handle_sources()?;
            audio.follow(self.voice.expects_sound())?;
            let advance = self.voice.move_ahead()?;
            self.note_first_pcm(advance);
            if self.voice.take_lost_setting() {
                let notice = messages::voices::setting_lost(self.desk.language);
                self.queue_notice(Scope::Reader, notice)?;
            }
            self.advance_say_all(advance.order)?;
            if advance.advanced {
                self.idle_wait.on_progress();
            } else {
                self.sleep_thread(upper_bound);
            }
        }
    }

    // Check lifecycle events, completed speech and pending control calls.
    fn poll_session(
        &mut self,
        upper_bound: Option<u32>,
        session: &mut dyn Lifecycle,
        audio: &mut dyn SoundOutput,
    ) -> Result<Option<SessionEnd>, LoopError> {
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
            let notice = messages::screen_reader::bluetooth_audio_notice(self.desk.language);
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
    fn handle_control(&mut self) -> Result<Option<SessionEnd>, LoopError> {
        let action = self
            .coexistence
            .as_mut()
            .and_then(Coexistence::session)
            .and_then(SessionBus::next_order);
        match action {
            Some(SessionOrder::Quit) => Ok(Some(SessionEnd::Stop)),
            Some(SessionOrder::ReloadPreferences) => Ok(Some(SessionEnd::Reload)),
            Some(SessionOrder::Present(message)) => {
                let cause = self.desk.causes.of_source(self.desk.marker.now_ns());
                self.desk.phrase.clear();
                let _ = self.desk.phrase.write_str(message.as_str());
                self.say_response_command(cause)?;
                Ok(None)
            }
            None => Ok(None),
        }
    }
}
