//! The time, the date, the battery and system usage, on request (f20.029).

use std::error::Error;
use std::io;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use domain::{CivilInstant, ReaderCommand};
use messages::command_notice::CommandNotice;
use messages::system_report::{write_battery, write_calendar, write_clock, write_usage};

use super::super::ReaderLoop;
use super::where_detailed::DOUBLE_PRESS;

mod keyboard_locks;

impl ReaderLoop {
    /// distributes the commands that report on the system.
    pub(super) fn execute_system_command(
        &mut self,
        reader_command: ReaderCommand,
    ) -> Result<(), Box<dyn Error>> {
        match reader_command {
            ReaderCommand::SayTheTime => self.say_time_pressed(),
            ReaderCommand::SayTheStateOfTheBattery => self.say_battery(),
            ReaderCommand::SayUseOfCpuANDMemory => self.say_usage(),
            ReaderCommand::SayTheStateOfTheModifiers => self.say_keyboard_locks(),
            ReaderCommand::ReadTheContentOfClipboard => self.read_clipboard(),
            ReaderCommand::ShowTheListOfActionsOfObject
            | ReaderCommand::SelectPreviousObjectAction
            | ReaderCommand::SelectNextObjectAction
            | ReaderCommand::ExecuteSelectedObjectAction => {
                self.execute_action_command(reader_command)
            }
            ReaderCommand::ShowTheListOfNotifications => self.toggle_notification_list(),
            ReaderCommand::MovePerRegionsLive(movement) => self.read_live_region(movement),
            ReaderCommand::ReadTheLastNotification
            | ReaderCommand::ReadTheNotificationNext
            | ReaderCommand::ReadTheNotificationPrevious => self.read_notification(reader_command),
            _ => Ok(()),
        }
    }

    /// the time; the second consecutive press says the date.
    fn say_time_pressed(&mut self) -> Result<(), Box<dyn Error>> {
        let now = Instant::now();
        let previous = self.commands.last_time.replace(now);
        let calendar = previous.is_some_and(|previous| now.duration_since(previous) < DOUBLE_PRESS);
        if calendar {
            self.commands.last_time = None;
        }
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        let Some(instant) = local_instant() else {
            return self.say_command_notice(CommandNotice::Unavailable);
        };
        self.phrase.clear();
        // the fixed buffer never returns an error
        let _ = if calendar {
            write_calendar(&mut self.phrase, instant, self.voice.language())
        } else {
            write_clock(&mut self.phrase, instant)
        };
        self.say_response_command(cause)
    }

    /// the main battery charge, or that there is none.
    fn say_battery(&mut self) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        let Ok(battery) = infrastructure_system::read_battery_level() else {
            return self.say_command_notice(CommandNotice::Unavailable);
        };
        self.phrase.clear();
        let _ = write_battery(&mut self.phrase, battery, self.voice.language());
        self.say_response_command(cause)
    }

    /// The processor load and the memory in use.
    fn say_usage(&mut self) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        let Ok(usage) = infrastructure_system::read_usage() else {
            return self.say_command_notice(CommandNotice::Unavailable);
        };
        self.phrase.clear();
        let _ = write_usage(&mut self.phrase, usage, self.voice.language());
        self.say_response_command(cause)
    }
}

// The time of the user, or nothing if their zone cannot be read. Without a zone it is UTC.
fn local_instant() -> Option<CivilInstant> {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let seconds = i64::try_from(seconds).ok()?;
    in_zone(seconds, infrastructure_system::local_offset(seconds))
}

fn in_zone(seconds: i64, offset: io::Result<i32>) -> Option<CivilInstant> {
    CivilInstant::from_seconds(seconds + i64::from(offset.ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    // At 01:30 UTC of a day it is still 22:30 of the one before in Córdoba.
    #[test]
    fn a_zone_that_cannot_be_read_gives_no_time() {
        let night = 1_798_162_200;
        let clock = |offset| {
            let mut text = String::new();
            write_clock(&mut text, in_zone(night, offset)?).ok()?;
            Some(text)
        };
        let (universal, local) = (clock(Ok(0)).unwrap(), clock(Ok(-3 * 3_600)).unwrap());
        assert_ne!(universal, local);
        assert!(clock(Err(io::ErrorKind::PermissionDenied.into())).is_none());
        assert!(clock(Err(io::ErrorKind::InvalidData.into())).is_none());
    }
}
