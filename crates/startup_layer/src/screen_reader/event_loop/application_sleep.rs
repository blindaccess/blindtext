//! Remember sleeping AT-SPI senders until the accessibility bus disconnects.

use std::error::Error;
use std::fmt::Write;

use domain::{ReaderCommand, TextFixed};
use messages::command_notice::CommandNotice;

use super::{CAPACITY_REFERENCE, ReaderLoop};
use crate::screen_reader::input_entry::EventOfInput;

// Bound storage on the input path.
#[derive(Default)]
pub(super) struct SleepingApps {
    entries: [TextFixed<CAPACITY_REFERENCE>; 16],
}

/// What the key did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Toggled {
    Asleep,
    Awake,
    /// No more applications can sleep, and none of the others may wake up by itself.
    Full,
}

impl SleepingApps {
    // Empty slots never match an absent focus.
    pub(super) fn contains(&self, sender: &str) -> bool {
        !sender.is_empty() && self.entries.iter().any(|entry| entry.as_str() == sender)
    }

    // Wake a sleeping sender, or remember it in a free place or in the one of a closed application.
    fn toggle(
        &mut self,
        sender: &TextFixed<CAPACITY_REFERENCE>,
        is_open: impl Fn(&str) -> bool,
    ) -> Toggled {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.as_str() == sender.as_str())
        {
            entry.clear();
            return Toggled::Awake;
        }
        let place = self
            .entries
            .iter_mut()
            .find(|entry| entry.is_empty() || !is_open(entry.as_str()));
        let Some(place) = place else {
            return Toggled::Full;
        };
        *place = *sender;
        Toggled::Asleep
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
        let mirror = self.live.service_ref().mirror();
        let is_open = |sender: &str| mirror.application_layer(sender).is_some();
        let sleeping = match self.commands.sleeping_apps.toggle(&self.bus, is_open) {
            Toggled::Asleep => true,
            Toggled::Awake => false,
            Toggled::Full => return self.say_command_notice(CommandNotice::TooManyAsleep),
        };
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
        let is_open = |_: &str| true;
        assert_eq!(apps.toggle(&first, is_open), Toggled::Asleep);
        assert!(!apps.contains(second.as_str()));
        assert_eq!(apps.toggle(&second, is_open), Toggled::Asleep);
        assert_eq!(apps.toggle(&first, is_open), Toggled::Awake);
        assert!(!apps.contains(first.as_str()));
        assert!(apps.contains(second.as_str()));
    }

    // With every place taken nobody wakes up, and only a closed application gives its place.
    #[test]
    fn no_application_wakes_up_by_itself() {
        let sender = |number: usize| {
            let mut sender = TextFixed::new_item();
            write!(sender, ":1.{number}").unwrap();
            sender
        };
        let mut apps = SleepingApps::default();
        for number in 0..16 {
            assert_eq!(apps.toggle(&sender(number), |_| true), Toggled::Asleep);
        }
        assert_eq!(apps.toggle(&sender(16), |_| true), Toggled::Full);
        assert!((0..16).all(|number| apps.contains(sender(number).as_str())));
        let is_open = |bus: &str| bus != ":1.7";
        assert_eq!(apps.toggle(&sender(16), is_open), Toggled::Asleep);
        assert!(!apps.contains(":1.7") && apps.contains(":1.0") && apps.contains(":1.16"));
    }
}
