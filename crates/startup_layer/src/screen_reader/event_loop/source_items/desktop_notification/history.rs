//! Reads the last notifications again.

use std::error::Error;
use std::fmt::Write as _;

use application_layer::desktop_notices::HistoryMove;
use domain::ReaderCommand;
use messages::notification_history::{
    write_history_boundary, write_history_position, write_list_opened,
};

use super::ReaderLoop;

impl ReaderLoop {
    /// Reads the chosen notification with one of the history shortcuts.
    pub(in crate::screen_reader::event_loop) fn read_notification(
        &mut self,
        command: ReaderCommand,
    ) -> Result<(), Box<dyn Error>> {
        let movement = match command {
            ReaderCommand::ReadTheLastNotification => HistoryMove::Latest,
            ReaderCommand::ReadTheNotificationPrevious => HistoryMove::Previous,
            ReaderCommand::ReadTheNotificationNext => HistoryMove::Next,
            _ => return Ok(()),
        };
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        let history = &mut self.announcement.notifications.history;
        let mention_position = history.stays_open(movement);
        self.phrase.clear();
        let language = self.voice.language();
        let _ = match history.read(movement) {
            Ok(entry) => {
                if mention_position {
                    let _ = write_history_position(
                        &mut self.phrase,
                        entry.position,
                        entry.total,
                        language,
                    );
                }
                self.phrase.write_str(entry.text)
            }
            Err(boundary) => write_history_boundary(&mut self.phrase, boundary, language),
        };
        self.say_response_command(cause)
    }

    /// Opens or closes the spoken list and announces the initial notice.
    pub(in crate::screen_reader::event_loop) fn toggle_notification_list(
        &mut self,
    ) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        let history = &mut self.announcement.notifications.history;
        let language = self.voice.language();
        self.phrase.clear();
        match history.toggle_list() {
            Ok(entry) => {
                let _ = write_list_opened(&mut self.phrase, entry.total, language);
                let _ =
                    write_history_position(&mut self.phrase, entry.position, entry.total, language);
                let _ = self.phrase.write_str(entry.text);
            }
            Err(boundary) => {
                let _ = write_history_boundary(&mut self.phrase, boundary, language);
            }
        }
        self.say_response_command(cause)
    }
}
