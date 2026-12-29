//! the loop learns of the key cut when it drains the input thread.

use messages::command_notice::CommandNotice;
use std::error::Error;

use domain::OperatingMode;

use super::ReaderLoop;
use super::lock_keys::LockKeys;
use crate::screen_reader::input_entry::EventOfInput;

impl ReaderLoop {
    // Uses the same profile that was registered with the compositor.
    #[must_use]
    pub(crate) fn with_key_reader(mut self, key_button: domain::ReaderKey) -> Self {
        self.commands.shortcuts = super::shortcuts::processor_for(key_button).ok();
        self.commands.lock_keys = LockKeys::starting(key_button, self.current_locks());
        self
    }

    /// drains the keys the input thread has already cut. The cut happened there; here only the
    /// loop's voice is synchronized and the keys and errors are counted.
    pub(super) fn handle_input(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(mut input_entry) = self.input_entry.take() else {
            return Ok(());
        };
        let mut end_point = None;
        loop {
            match input_entry.next_event() {
                Ok(Some(input_event)) => self.register_key(&input_event)?,
                Ok(None) => break,
                Err(reason_code) => {
                    end_point = Some(reason_code);
                    break;
                }
            }
        }
        // The finished service is joined during shutdown.
        if let Some(reason_code) = end_point {
            self.counters.input_end = u32::from(reason_code as u8);
            self.lose_the_keyboard();
        } else {
            self.sync_pass_through(&input_entry)?;
            self.sync_web_navigation(&input_entry)?;
            self.input_entry = Some(input_entry);
        }
        Ok(())
    }

    /// synchronizes the voice with a cut made by the input thread: the current phrase is not
    /// resumed and the producer is bound to the new generation.
    fn register_key(&mut self, input_event: &EventOfInput) -> Result<(), Box<dyn Error>> {
        let cut = input_event.result_cutoff.is_some();
        let goes_on = self.follow_speech_pause(input_event.input_event, cut);
        let reader_command = self.note_key(input_event);
        // Every cut of the input thread is a cause, also a failed one or in a sleeping application.
        if input_event.answered || input_event.result_cutoff.is_some() {
            self.origin_state.key_cut();
        }
        if self.voice.silence.sleeping {
            return self.handle_sleep_key(reader_command, input_event);
        }
        if goes_on {
            self.resume_speech()?;
        }
        self.handle_awake_key(reader_command, input_event)
    }

    // Apply normal speech cutoff and dispatch a reader shortcut.
    fn handle_awake_key(
        &mut self,
        reader_command: Option<domain::ReaderCommand>,
        input_event: &EventOfInput,
    ) -> Result<(), Box<dyn Error>> {
        if self.adopt_key_cut(input_event)? || input_event.answered {
            self.follow_key(reader_command, input_event)?;
        }
        self.follow_lock_key(input_event.input_event)?;
        self.dispatch_input_command(reader_command)
    }

    // Take over the voice that the input thread cut with this key, if it did.
    fn adopt_key_cut(&mut self, input_event: &EventOfInput) -> Result<bool, Box<dyn Error>> {
        let Some(outcome) = &input_event.result_cutoff else {
            return Ok(false);
        };
        if outcome.is_err() {
            self.counters.cuts_failed += 1;
            return Ok(false);
        }
        self.counters.cuts_key += 1;
        if self.retry.on_focus().is_some() {
            self.counters.texts_cut += 1;
        }
        self.voice.adopt_cutoff()?;
        if input_event.input_event.control_check() {
            self.cut_terminal_output();
        }
        Ok(true)
    }

    // Prepare what a key of the application may change, and its echo.
    fn follow_key(
        &mut self,
        reader_command: Option<domain::ReaderCommand>,
        input_event: &EventOfInput,
    ) -> Result<(), Box<dyn Error>> {
        self.cancel_copy();
        self.forget_line_heard();
        if reader_command.is_some() {
            return Ok(());
        }
        let key = input_event.input_event;
        self.announcement.selection.note_key(key.symbol);
        self.record_terminal_key(input_event);
        self.note_navigation(key.symbol, key.current_status);
        self.register_copy(key.symbol, key.current_status);
        self.register_key_of_edition(key.symbol, key.current_status);
        self.note_typed_letter(key);
        self.echo_of_key(input_event)
    }

    // Handle capture changes before normal commands.
    fn dispatch_input_command(
        &mut self,
        command: Option<domain::ReaderCommand>,
    ) -> Result<(), Box<dyn Error>> {
        match command {
            Some(domain::ReaderCommand::ToggleTheModeSleeping) => self.toggle_sleep(),
            Some(domain::ReaderCommand::PassNextKey) => {
                self.commands.web_navigation.bypass = true;
                Ok(())
            }
            Some(command) => self.execute_command(command),
            None if std::mem::take(&mut self.commands.web_navigation.is_late_key) => {
                self.say_command_notice(CommandNotice::Unavailable)
            }
            None => Ok(()),
        }
    }

    /// notes the key before handling its cut: resolves the shortcut and cuts say-all.
    fn note_key(&mut self, input_event: &EventOfInput) -> Option<domain::ReaderCommand> {
        let mode = input_event.captured_mode;
        // the processor sees all events, including those of Insert and the captured ones.
        let reader_command = self.commands.shortcuts.as_mut().and_then(|shortcuts| {
            shortcuts.change_mode(mode);
            shortcuts.execute_processing(input_event.input_event).ok()
        });
        // a key that was taken for the page may arrive when the page is already left
        let is_late = mode == OperatingMode::Navigation
            && !self.commands.web_navigation.requested()
            && reader_command.is_some_and(|solved| solved.input_event.modifiers_virtual == 0);
        let reader_command = reader_command.and_then(|solved| solved.reader_command);
        self.commands.web_navigation.is_late_key = is_late && reader_command.is_some();
        let reader_command = reader_command.filter(|_| !is_late);
        if !input_event.input_event.pressed_key() {
            self.note_release(input_event.input_event.symbol);
            return reader_command;
        }
        self.note_web_link_activation(input_event.input_event.symbol, reader_command.is_some());
        self.writing
            .confirmed
            .dead_key
            .observe(input_event.input_event, reader_command.is_some());
        self.cancel_read_clipboard();
        self.note_key_after_copy();
        self.cancel_object_move();
        self.cancel_table_navigation();
        self.cancel_activation_lookup();
        self.cancel_attributes_character();
        self.cancel_answers();
        self.leave_line_of_answer();
        self.cancel_echo_of_fragment();
        self.commands.loading.cancel_load_reading();
        self.pause_say_all();
        self.leave_say_all();
        if reader_command.is_some() {
            // The line of an arrow would come late and over the answer of this command.
            self.forget_navigation();
        }
        reader_command
    }
}
