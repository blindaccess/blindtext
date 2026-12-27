//! Remember sleeping AT-SPI senders until the accessibility bus disconnects.

use std::error::Error;
use std::fmt::Write;

use domain::{ReaderCommand, TextFixed};
use messages::command_notice::CommandNotice;

use super::{CAPACITY_REFERENCE, ReaderLoop};
use crate::screen_reader::input_entry::EventOfInput;

// Bound storage on the input path and rotate slots when full.
#[derive(Default)]
pub(super) struct SleepingApps {
    entries: [TextFixed<CAPACITY_REFERENCE>; 16],
    next: usize,
}

impl SleepingApps {
    // Empty slots never match an absent focus.
    pub(super) fn contains(&self, sender: &str) -> bool {
        !sender.is_empty() && self.entries.iter().any(|entry| entry.as_str() == sender)
    }

    // Remove a sleeping sender or remember the current connection.
    fn toggle(&mut self, sender: &TextFixed<CAPACITY_REFERENCE>) -> bool {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.as_str() == sender.as_str())
        {
            entry.clear();
            return false;
        }
        let index = self
            .entries
            .iter()
            .position(|entry| entry.as_str().is_empty())
            .unwrap_or(self.next);
        self.entries[index] = *sender;
        self.next = (index + 1) % self.entries.len();
        true
    }
}

impl ReaderLoop {
    // Keep the speech generation current while ignoring ordinary commands.
    pub(super) fn handle_sleep_key(
        &mut self,
        command: Option<ReaderCommand>,
        event: &EventOfInput,
    ) -> Result<(), Box<dyn Error>> {
        if matches!(event.result_cutoff, Some(Ok(()))) {
            self.voice.adopt_cutoff()?;
        }
        if command == Some(ReaderCommand::ToggleTheModeSleeping) {
            self.toggle_sleep()?;
        }
        Ok(())
    }

    // Speak the transition before suppressing output for this sender.
    pub(super) fn toggle_sleep(&mut self) -> Result<(), Box<dyn Error>> {
        if self.bus.as_str().is_empty() || self.bus.trimmed() {
            return self.say_command_notice(CommandNotice::NoFocus);
        }
        let sleeping = self.commands.sleeping_apps.toggle(&self.bus);
        self.voice.silence.sleeping = false;
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        self.phrase.clear();
        let _ = self
            .phrase
            .write_str(messages::sleep_mode(self.voice.language(), sleeping));
        self.say_response_command(cause)?;
        self.voice.silence.sleeping = sleeping;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Waking one sender must leave the other sender asleep.
    #[test]
    fn wake_only_the_focused_sender() {
        let mut apps = SleepingApps::default();
        let mut first = TextFixed::new_item();
        let mut second = TextFixed::new_item();
        first.write_str(":1.2").unwrap();
        second.write_str(":1.23").unwrap();
        assert!(!apps.contains(""));
        assert!(apps.toggle(&first));
        assert!(!apps.contains(second.as_str()));
        assert!(apps.toggle(&second));
        assert!(!apps.toggle(&first));
        assert!(!apps.contains(first.as_str()));
        assert!(apps.contains(second.as_str()));
    }
}
