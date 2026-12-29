//! coexistence with another reader on the keyboard monitor (f08.002).
//!
//! the session bus watchdog reports when the monitor is free and when Orca appears or leaves. here
//! it is decided with `domain::StateKeyboard`: if Orca appears, the reader releases the monitor
//! and goes silent; if the monitor is free and Orca is absent, it requests it again and says hello.

use std::time::Instant;

use domain::{Occurrence, Reaction, StateKeyboard};
use infrastructure_speech::ErrorEngineSpeech;
use infrastructure_wayland::coexistence::Watcher;
use infrastructure_wayland::{ErrorMonitorKeyboard, ErrorStartInput};
use messages::screen_reader::ReaderAnnouncement;

use super::ReaderLoop;
use application_layer::waiting_speech::Scope;

mod edit_clipboard;
mod read_clipboard;
mod renewal;
use crate::screen_reader::input_entry::{Keyboard, ThreadOfInput};
use crate::screen_reader::reader_start::SessionLink;
use crate::screen_reader::thread_priority::ThreadPriority;

use application_layer::keyboard_retry::KeyboardRetry;

/// the bus notices and what is needed to reopen the monitor.
pub(crate) struct Coexistence {
    /// The session bus, or nothing while no connection has been made.
    link: Option<SessionLink>,
    /// This reader has a name in the bus, which another one could take.
    has_name: bool,
    reading: Option<read_clipboard::PendingClipboard>,
    editing: Option<edit_clipboard::PendingClipboardEdit>,
    keyboard: Keyboard,
    current_status: StateKeyboard,
    /// Orca has the keyboard, and the voice had no room to say so.
    owes_notice: bool,
    /// the thread of a reopened input, to stop it when yielding or closing.
    threadlet: Option<ThreadOfInput>,
    retry: KeyboardRetry,
    renewal: renewal::BusRenewal,
    priority: ThreadPriority,
}

impl Coexistence {
    // Take the news that the system left the audio without real time.
    pub(super) fn take_audio_denied(&self) -> bool {
        self.priority.take_audio_denied()
    }

    // Retain ownership of the reader name until input and audio are fully closed.
    pub(super) fn into_watcher(self) -> Option<Watcher> {
        self.link.map(|link| link.watcher)
    }

    // The connection with the session bus, if there is one.
    pub(super) fn watcher(&mut self) -> Option<&mut Watcher> {
        self.link.as_mut().map(|link| &mut link.watcher)
    }

    /// arms coexistence with the startup state.
    pub(crate) fn new(
        link: Option<SessionLink>,
        has_name: bool,
        keyboard: Keyboard,
        current_status: StateKeyboard,
        priority: ThreadPriority,
    ) -> Self {
        let now = Instant::now();
        let mut renewal = renewal::BusRenewal::default();
        if link.is_none() {
            renewal.note_loss(now);
        }
        Self {
            link,
            has_name,
            reading: None,
            editing: None,
            keyboard,
            current_status,
            owes_notice: false,
            threadlet: None,
            retry: KeyboardRetry::new(now),
            renewal,
            priority,
        }
    }
}

impl ReaderLoop {
    /// enables coexistence with another reader on the keyboard monitor (f08.002).
    #[must_use]
    pub(crate) fn with_coexistence(mut self, coexistence: Coexistence) -> Self {
        // Without the session bus nobody tells when another reader leaves, so this one speaks.
        if coexistence.link.is_none() {
            self.voice.unmute();
        }
        self.coexistence = Some(coexistence);
        self
    }

    /// handles the coexistence notices that arrived: it does not poll, the bus has already left
    /// them noted.
    pub(super) fn handle_coexistence(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.note_clipboard_changes();
        self.follow_orca()?;
        self.tell_yielded_keyboard()?;
        self.renew_session_bus()?;
        self.advance_read_clipboard()?;
        self.advance_reviewed_copy()?;
        self.tell_uncaptured_keyboard()?;
        self.retry_without_keyboard()
    }

    // Keep the time of the last copy, and notice that the bus closed the connection.
    fn note_clipboard_changes(&mut self) {
        let Some(coexistence) = self.coexistence.as_mut() else {
            return;
        };
        let Some(link) = coexistence.link.as_mut() else {
            return;
        };
        if let Some(hour) = link.watcher.last_copy() {
            self.value_copy.last_change = Some(self.indicator.nanos_of(hour));
        }
        if link.watcher.is_closed() {
            coexistence.renewal.note_loss(Instant::now());
        } else {
            link.watcher.keep_copies_watched();
        }
    }

    // Compare what the bus says of Orca with what the reader has already done about it.
    fn follow_orca(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let Some(coexistence) = self.coexistence.as_ref() else {
            return Ok(());
        };
        let Some(link) = coexistence.link.as_ref() else {
            return Ok(());
        };
        let orca = link.watcher.look_at_orca();
        if orca.is_present != coexistence.current_status.orca {
            self.apply_occurrence(if orca.is_present {
                Occurrence::OrcaStarted
            } else {
                Occurrence::OrcaWas
            })?;
        }
        if orca.released_keyboard {
            self.apply_occurrence(Occurrence::MonitorFree)?;
        }
        Ok(())
    }

    /// applies a bus notice: updates the state and does whatever is needed.
    fn apply_occurrence(&mut self, incident: Occurrence) -> Result<(), Box<dyn std::error::Error>> {
        let Some(coexistence) = self.coexistence.as_mut() else {
            return Ok(());
        };
        let (current_status, reaction) = coexistence.current_status.apply(incident);
        coexistence.current_status = current_status;
        // once Orca has left, saying that it has the keyboard would silence the reader again
        coexistence.owes_notice &= current_status.orca;
        match reaction {
            Reaction::Nothing => Ok(()),
            Reaction::Yield => self.yield_the_keyboard(),
            Reaction::Reopen => self.reopen_the_keyboard(),
        }
    }

    // Ask for the keyboard again while the reader does not have it and Orca is not there.
    fn retry_without_keyboard(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let Some(coexistence) = self.coexistence.as_mut() else {
            return Ok(());
        };
        let status = coexistence.current_status;
        if status.have || status.orca || !coexistence.retry.due(Instant::now()) {
            return Ok(());
        }
        self.reopen_the_keyboard()?;
        self.tell_lost_keyboard()
    }

    // The input service ended by itself: the reader has no keys, so ask for them soon.
    pub(super) fn lose_the_keyboard(&mut self) {
        if let Some(coexistence) = self.coexistence.as_mut() {
            coexistence.threadlet = None;
            coexistence.current_status.have = false;
            coexistence.retry = KeyboardRetry::after_loss(Instant::now());
        }
    }

    // Tell once that the keyboard was lost and did not come back at the first attempt.
    fn tell_lost_keyboard(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let untold = |coexistence: &mut Coexistence| coexistence.retry.take_untold();
        if !self.coexistence.as_mut().is_some_and(untold) {
            return Ok(());
        }
        self.queue_notice(Scope::Keyboard, self.missing_shortcuts())
    }

    // Tell that the reader's own keyboard could not take any, so no key will reach the reader.
    fn tell_uncaptured_keyboard(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let now = Instant::now();
        let without =
            |coexistence: &mut Coexistence| coexistence.keyboard.take_without_keyboard(now);
        if !self.coexistence.as_mut().is_some_and(without) {
            return Ok(());
        }
        self.queue_notice(Scope::Keyboard, self.missing_shortcuts())
    }

    // Say why the reader has no shortcuts.
    pub(super) fn missing_shortcuts(&self) -> &'static str {
        let coexistence = self.coexistence.as_ref();
        let updated = coexistence.is_some_and(|coexistence| coexistence.keyboard.desktop_updated);
        messages::diagnostics::shortcuts_unavailable(updated, self.voice.language())
    }

    // The locks of the reader's own keyboard, whose lights do not follow them.
    pub(super) fn own_keyboard_locks(&self) -> Option<domain::KeyboardLocks> {
        self.coexistence.as_ref()?.keyboard.own_locks()
    }

    /// Orca appeared: the monitor is released, announced, and silence follows. releasing the input
    /// client ends its thread, and with it the connection that carries the name.
    fn yield_the_keyboard(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let Some(coexistence) = self.coexistence.as_mut() else {
            return Ok(());
        };
        coexistence.threadlet = None;
        coexistence.retry = KeyboardRetry::new(Instant::now());
        coexistence.owes_notice = true;
        self.input_entry = None;
        self.voice.cut_off()?;
        self.voice.mute_audio();
        self.tell_yielded_keyboard()
    }

    // Say that Orca has the keyboard, the only thing that is said while it is there. A voice without
    // room is asked again in the next round.
    fn tell_yielded_keyboard(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let owes = |coexistence: &mut Coexistence| std::mem::take(&mut coexistence.owes_notice);
        if !self.coexistence.as_mut().is_some_and(owes) {
            return Ok(());
        }
        self.voice.unmute();
        let notice = ReaderAnnouncement::KeyboardOccupied.text(self.voice.language());
        let said = self.voice.say(notice);
        self.voice.mute_audio();
        if let (Err(ErrorEngineSpeech::QueueFull), Some(coexistence)) =
            (&said, self.coexistence.as_mut())
        {
            coexistence.owes_notice = true;
            return Ok(());
        }
        Ok(said?)
    }

    // Adjust the workers opened by a new bus or input connection.
    pub(super) fn restore_worker_slices(&self) {
        if let Some(coexistence) = &self.coexistence {
            coexistence.priority.restore_slices();
        }
    }

    // Nobody else speaks, so the reader does, although its keys have not come back.
    fn speak_without_keyboard(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if !self.voice.unmute() {
            return Ok(());
        }
        self.queue_notice(Scope::Keyboard, self.missing_shortcuts())
    }

    /// the monitor is free: it is requested again and, if obtained, says hello.
    fn reopen_the_keyboard(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let Some(coexistence) = self.coexistence.as_mut() else {
            return Ok(());
        };
        coexistence.retry.attempt(Instant::now());
        let opened = coexistence.keyboard.open_resource();
        let (input_entry, keycaps) = match opened {
            Ok(Some(opened)) => opened,
            // Another reader has the keys, and it is the one that speaks.
            Err(ErrorStartInput::Monitor(ErrorMonitorKeyboard::Busy)) => return Ok(()),
            Ok(None) | Err(_) => return self.speak_without_keyboard(),
        };
        coexistence.threadlet = Some(input_entry.threadlet);
        coexistence.current_status.have = true;
        coexistence.owes_notice = false;
        coexistence.retry = KeyboardRetry::new(Instant::now());
        // Each key wakes this thread, as in the first opening.
        input_entry.client.register_consumer(std::thread::current());
        self.input_entry = Some(input_entry.client);
        self.announcement
            .unsaid
            .leave_if(|scope| scope == Scope::Keyboard);
        self.origin_state.replace_keys(keycaps);
        // The release of a reader key may have been lost with the previous service.
        if let Some(shortcuts) = self.commands.shortcuts.as_mut() {
            shortcuts.restart_service();
        }
        self.restore_worker_slices();
        self.voice.unmute();
        let greeting = ReaderAnnouncement::Active.text(self.voice.language());
        match self.voice.say(greeting) {
            Err(ErrorEngineSpeech::QueueFull) => self.keep_unsaid_notice(Scope::Reader, greeting),
            said => said?,
        }
        Ok(())
    }
}
