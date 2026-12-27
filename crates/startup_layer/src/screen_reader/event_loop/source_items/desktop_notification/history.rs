//! Keeps recent notifications in memory so they can be read again.

use std::collections::VecDeque;
use std::error::Error;
use std::fmt::Write as _;

use domain::{ReaderCommand, TextFixed};
use messages::notification_history::{
    HistoryBoundary, write_history_boundary, write_history_position, write_list_opened,
};
use messages::speak_focus::CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS;

use super::ReaderLoop;

const MAXIMUM_NOTIFICATIONS: usize = 20;
type NotificationText = TextFixed<CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS>;

#[derive(Clone, Copy)]
enum Move {
    Latest,
    Previous,
    Next,
}

struct NotificationEntry<'a> {
    text: &'a str,
    position: usize,
    total: usize,
}

pub(super) struct NotificationHistory {
    entries: VecDeque<NotificationText>,
    selected: Option<usize>,
    list_open: bool,
}

impl Default for NotificationHistory {
    // Reserves the history once, when the reader starts.
    fn default() -> Self {
        Self {
            entries: VecDeque::with_capacity(MAXIMUM_NOTIFICATIONS),
            selected: None,
            list_open: false,
        }
    }
}

impl NotificationHistory {
    // Saves the last notice and keeps the selection if it is still available.
    pub(super) fn remember(&mut self, text: &NotificationText) {
        if self.entries.len() == MAXIMUM_NOTIFICATIONS {
            self.entries.pop_front();
            self.selected = self.selected.and_then(|index| index.checked_sub(1));
        }
        self.entries.push_back(*text);
    }

    // Opens the list at the most recent notice or closes an open list.
    fn toggle_list(&mut self) -> Result<NotificationEntry<'_>, HistoryBoundary> {
        if self.list_open {
            self.list_open = false;
            return Err(HistoryBoundary::Closed);
        }
        if self.entries.is_empty() {
            return Err(HistoryBoundary::Empty);
        }
        self.list_open = true;
        self.read(Move::Latest)
    }

    // Moves the cursor without jumping to the other end.
    fn read(&mut self, movement: Move) -> Result<NotificationEntry<'_>, HistoryBoundary> {
        let latest = self
            .entries
            .len()
            .checked_sub(1)
            .ok_or(HistoryBoundary::Empty)?;
        let index = match (movement, self.selected) {
            (Move::Latest, _) | (_, None) => latest,
            (Move::Previous, Some(index)) => index.checked_sub(1).ok_or(HistoryBoundary::First)?,
            (Move::Next, Some(index)) if index < latest => index + 1,
            (Move::Next, Some(_)) => return Err(HistoryBoundary::Last),
        };
        self.selected = Some(index);
        Ok(NotificationEntry {
            text: self.entries[index].as_str(),
            position: latest - index + 1,
            total: self.entries.len(),
        })
    }
}

impl ReaderLoop {
    /// Reads the chosen notification with one of the history shortcuts.
    pub(in crate::screen_reader::event_loop) fn read_notification(
        &mut self,
        command: ReaderCommand,
    ) -> Result<(), Box<dyn Error>> {
        let movement = match command {
            ReaderCommand::ReadTheLastNotification => Move::Latest,
            ReaderCommand::ReadTheNotificationPrevious => Move::Previous,
            ReaderCommand::ReadTheNotificationNext => Move::Next,
            _ => return Ok(()),
        };
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        let history = &mut self.announcement.notifications.history;
        if matches!(movement, Move::Latest) {
            history.list_open = false;
        }
        let mention_position = history.list_open;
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

#[cfg(test)]
mod tests {
    use super::*;

    // Inserts a phrase the way the notification receiver does.
    fn push(history: &mut NotificationHistory, text: &str) {
        let mut phrase = NotificationText::new_item();
        let _ = phrase.write_str(text);
        history.remember(&phrase);
    }

    #[test]
    fn reads_the_newest_entry_and_stops_at_either_end() {
        let mut history = NotificationHistory::default();
        assert_eq!(
            history.read(Move::Latest).map(|entry| entry.text),
            Err(HistoryBoundary::Empty)
        );
        push(&mut history, "primera");
        push(&mut history, "segunda");
        assert_eq!(
            history.read(Move::Latest).map(|entry| entry.text),
            Ok("segunda")
        );
        assert_eq!(
            history.read(Move::Next).map(|entry| entry.text),
            Err(HistoryBoundary::Last)
        );
        assert_eq!(
            history.read(Move::Previous).map(|entry| entry.text),
            Ok("primera")
        );
        assert_eq!(
            history.read(Move::Previous).map(|entry| entry.text),
            Err(HistoryBoundary::First)
        );
        assert_eq!(
            history.read(Move::Next).map(|entry| entry.text),
            Ok("segunda")
        );
    }

    #[test]
    fn drops_the_oldest_entry_without_moving_a_preserved_selection() {
        let mut history = NotificationHistory::default();
        for index in 0..MAXIMUM_NOTIFICATIONS {
            push(&mut history, &index.to_string());
        }
        assert_eq!(history.read(Move::Latest).map(|entry| entry.text), Ok("19"));
        assert_eq!(
            history.read(Move::Previous).map(|entry| entry.text),
            Ok("18")
        );
        push(&mut history, "20");
        assert_eq!(history.entries.len(), MAXIMUM_NOTIFICATIONS);
        assert_eq!(history.entries.front().map(TextFixed::as_str), Some("1"));
        assert_eq!(history.read(Move::Next).map(|entry| entry.text), Ok("19"));
        assert_eq!(history.read(Move::Next).map(|entry| entry.text), Ok("20"));
    }

    #[test]
    fn list_opens_on_the_newest_entry_and_preserves_browsing_position() {
        let mut history = NotificationHistory::default();
        assert!(matches!(history.toggle_list(), Err(HistoryBoundary::Empty)));
        push(&mut history, "primera");
        push(&mut history, "segunda");
        let opened = history
            .toggle_list()
            .map(|entry| (entry.text, entry.position, entry.total));
        assert_eq!(opened, Ok(("segunda", 1, 2)));
        let previous = history
            .read(Move::Previous)
            .map(|entry| (entry.text, entry.position, entry.total));
        assert_eq!(previous, Ok(("primera", 2, 2)));
        assert!(matches!(
            history.toggle_list(),
            Err(HistoryBoundary::Closed)
        ));
        assert!(!history.list_open);
    }
}
