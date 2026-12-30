//! Control silences the voice, and Control again goes on from there.

use crate::LoopError;
use std::fmt::Write as _;
use std::time::Instant;

use application_layer::held_speech::{HeldReading, HeldSpeech};
use domain::{ClassAnnouncement, KeyEvent};

use super::super::ReaderLoop;
use super::super::continuous_reading::WebSayAll;

impl ReaderLoop {
    // Follow a key before it ends the reading, and tell whether the voice has to go on.
    pub(in super::super) fn follow_speech_pause(&mut self, key: KeyEvent, cut: bool) -> bool {
        if !key.control_check() {
            if key.pressed_key() {
                self.forget_held_speech();
            }
            if cut {
                self.voice.forget_unheard();
            }
            return false;
        }
        if cut && self.hold_speech() {
            return false;
        }
        let held = self.commands.held.as_mut();
        held.is_some_and(|held| held.follow(key.pressed_key()))
    }

    // Keep what Control has just silenced, and tell whether there was something.
    fn hold_speech(&mut self) -> bool {
        let unheard = self.voice.take_unheard();
        let reading = if self.commands.say_all.is_some() {
            HeldReading::Text
        } else if let Some(mut page) = self.commands.web_say_all.take() {
            page.stop_line();
            HeldReading::Page(Box::new(page))
        } else {
            HeldReading::None
        };
        let Some(newer) = HeldSpeech::hold(unheard, reading, Instant::now()) else {
            return false;
        };
        let before = match self.commands.held.as_mut() {
            Some(held) => held.replace(newer),
            None => self.commands.held.replace(newer),
        };
        self.discard_held(before);
        true
    }

    // Leave what was silenced, with the questions of its page.
    fn discard_held(&mut self, held: Option<HeldSpeech<Box<WebSayAll>>>) {
        if let Some(HeldReading::Page(page)) = held.map(HeldSpeech::into_reading) {
            self.discard_page_reading(*page);
        }
    }

    pub(in super::super) fn forget_held_speech(&mut self) {
        let held = self.commands.held.take();
        self.discard_held(held);
    }

    // The page loads again, so what was read of it is old.
    pub(in super::super) fn forget_held_page(&mut self) {
        if self.commands.held.as_ref().is_some_and(HeldSpeech::is_page) {
            self.forget_held_speech();
        }
    }

    // Say what was left, and go on with the reading after it.
    pub(in super::super) fn resume_speech(&mut self) -> Result<(), LoopError> {
        let focus = self.focus_current();
        let Some(mut held) = self.commands.held.take() else {
            return Ok(());
        };
        if let Some(first) = held.resume(focus) {
            self.phrase.clear();
            let _ = self.phrase.write_str(&first);
            self.commands.cause = self.causes.of_source(self.marker.now_ns());
            self.say_response_command(self.commands.cause)?;
        }
        self.commands.held = Some(held);
        self.follow_resumed_speech()
    }

    // Say the rest once the voice has taken the first phrase, or something newer replaced it.
    pub(in super::super) fn follow_resumed_speech(&mut self) -> Result<(), LoopError> {
        if self.announcement.refused.is_some() {
            return Ok(());
        }
        let Some(held) = self.commands.held.take_if(|held| held.is_following()) else {
            return Ok(());
        };
        let rest = held.into_rest(Instant::now());
        for phrase in rest.phrases {
            self.speak_in(rest.scope, &phrase, ClassAnnouncement::Notification)?;
        }
        match rest.reading {
            HeldReading::None => {}
            HeldReading::Text => self.resume_say_all(),
            // another reading of the page may have started meanwhile
            HeldReading::Page(page) if self.commands.web_say_all.is_some() => {
                self.discard_page_reading(*page);
            }
            HeldReading::Page(mut page) => {
                page.add_pause(rest.pause);
                self.commands.web_say_all = Some(*page);
            }
        }
        Ok(())
    }
}
