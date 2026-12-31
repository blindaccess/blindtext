//! Keeps recent notifications in memory so they can be read again.

use std::collections::VecDeque;

use domain::TextFixed;
use messages::notification_history::HistoryBoundary;
use messages::speak_focus::CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS;

const MAXIMUM_NOTIFICATIONS: usize = 20;
/// The words of a notice.
pub type NotificationText = TextFixed<CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS>;

/// Where the user goes in the history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryMove {
    Latest,
    Previous,
    Next,
}

/// A notice of the history, and its place from the newest one.
#[derive(Clone, Copy, Debug)]
pub struct NotificationEntry<'a> {
    pub text: &'a str,
    pub position: usize,
    pub total: usize,
}

/// The last notices, and the one that the user read.
#[derive(Debug)]
pub struct NotificationHistory {
    /// Each notice with the turn in which it came.
    entries: VecDeque<(u64, NotificationText)>,
    selected: Option<usize>,
    /// The one that the user read has left, so the place is before the first one.
    is_before_first: bool,
    list_open: bool,
}

impl Default for NotificationHistory {
    // Reserves the history once, when the reader starts.
    fn default() -> Self {
        Self {
            entries: VecDeque::with_capacity(MAXIMUM_NOTIFICATIONS),
            selected: None,
            is_before_first: false,
            list_open: false,
        }
    }
}

impl NotificationHistory {
    /// Saves a notice in the order in which they came, whichever was answered first, and keeps the
    /// selection if it is still available.
    pub fn remember(&mut self, text: &NotificationText, turn: u64) {
        if self.entries.len() == MAXIMUM_NOTIFICATIONS {
            // one that came before all of them, and was answered late, is the one that leaves
            if self.entries.front().is_some_and(|(first, _)| turn < *first) {
                return;
            }
            self.entries.pop_front();
            if self.selected == Some(0) {
                self.is_before_first = true;
            }
            self.selected = self.selected.and_then(|index| index.checked_sub(1));
        }
        let place = self
            .entries
            .partition_point(|(earlier, _)| *earlier <= turn);
        self.entries.insert(place, (turn, *text));
        if let Some(selected) = self.selected.as_mut().filter(|index| **index >= place) {
            *selected += 1;
        }
    }

    /// Opens the list at the most recent notice or closes an open list.
    ///
    /// # Errors
    ///
    /// There is no notice, or the list has just been closed.
    pub fn toggle_list(&mut self) -> Result<NotificationEntry<'_>, HistoryBoundary> {
        if self.list_open {
            self.list_open = false;
            return Err(HistoryBoundary::Closed);
        }
        if self.entries.is_empty() {
            return Err(HistoryBoundary::Empty);
        }
        self.list_open = true;
        self.read(HistoryMove::Latest)
    }

    /// Tells whether the list is open. The last notice is read out of it, so it closes.
    pub fn stays_open(&mut self, movement: HistoryMove) -> bool {
        self.list_open &= movement != HistoryMove::Latest;
        self.list_open
    }

    // The place where a movement goes, or the end that it finds.
    fn place_after(&self, movement: HistoryMove, latest: usize) -> Result<usize, HistoryBoundary> {
        match (movement, self.selected) {
            (HistoryMove::Previous, None) if self.is_before_first => Err(HistoryBoundary::First),
            (HistoryMove::Next, None) if self.is_before_first => Ok(0),
            (HistoryMove::Latest, _) | (_, None) => Ok(latest),
            (HistoryMove::Previous, Some(index)) => {
                index.checked_sub(1).ok_or(HistoryBoundary::First)
            }
            (HistoryMove::Next, Some(index)) if index < latest => Ok(index + 1),
            (HistoryMove::Next, Some(_)) => Err(HistoryBoundary::Last),
        }
    }

    /// Moves the cursor without jumping to the other end.
    ///
    /// # Errors
    ///
    /// There is no notice there.
    pub fn read(
        &mut self,
        movement: HistoryMove,
    ) -> Result<NotificationEntry<'_>, HistoryBoundary> {
        let latest = self
            .entries
            .len()
            .checked_sub(1)
            .ok_or(HistoryBoundary::Empty)?;
        let index = self.place_after(movement, latest)?;
        self.selected = Some(index);
        self.is_before_first = false;
        let (_, text) = self.entries.get(index).ok_or(HistoryBoundary::Empty)?;
        Ok(NotificationEntry {
            text: text.as_str(),
            position: latest - index + 1,
            total: self.entries.len(),
        })
    }
}

#[cfg(test)]
mod test_suite {
    use std::fmt::Write as _;

    use super::*;

    // Inserts a phrase the way the notification receiver does.
    fn push(history: &mut NotificationHistory, text: &str) {
        let mut phrase = NotificationText::new();
        let _ = phrase.write_str(text);
        let turn = history.entries.back().map_or(0, |(last, _)| last + 1);
        history.remember(&phrase, turn);
    }

    // With the list full, one that was answered late does not take the place of a newer one.
    #[test]
    fn a_late_answer_does_not_push_a_newer_notice_out() {
        let mut history = NotificationHistory::default();
        for turn in 2..22 {
            history.remember(&NotificationText::new(), turn);
        }
        history.selected = Some(0);
        history.remember(&NotificationText::new(), 1);
        let turns: Vec<_> = history.entries.iter().map(|(turn, _)| *turn).collect();
        assert_eq!(turns, (2..22).collect::<Vec<_>>());
        assert_eq!(history.selected, Some(0));
    }

    #[test]
    fn reads_the_newest_entry_and_stops_at_either_end() {
        let mut history = NotificationHistory::default();
        assert_eq!(
            history.read(HistoryMove::Latest).map(|entry| entry.text),
            Err(HistoryBoundary::Empty)
        );
        push(&mut history, "primera");
        push(&mut history, "segunda");
        assert_eq!(
            history.read(HistoryMove::Latest).map(|entry| entry.text),
            Ok("segunda")
        );
        assert_eq!(
            history.read(HistoryMove::Next).map(|entry| entry.text),
            Err(HistoryBoundary::Last)
        );
        assert_eq!(
            history.read(HistoryMove::Previous).map(|entry| entry.text),
            Ok("primera")
        );
        assert_eq!(
            history.read(HistoryMove::Previous).map(|entry| entry.text),
            Err(HistoryBoundary::First)
        );
        assert_eq!(
            history.read(HistoryMove::Next).map(|entry| entry.text),
            Ok("segunda")
        );
    }

    #[test]
    fn drops_the_oldest_entry_without_moving_a_preserved_selection() {
        let mut history = NotificationHistory::default();
        for index in 0..MAXIMUM_NOTIFICATIONS {
            push(&mut history, &index.to_string());
        }
        assert_eq!(
            history.read(HistoryMove::Latest).map(|entry| entry.text),
            Ok("19")
        );
        assert_eq!(
            history.read(HistoryMove::Previous).map(|entry| entry.text),
            Ok("18")
        );
        push(&mut history, "20");
        assert_eq!(history.entries.len(), MAXIMUM_NOTIFICATIONS);
        let first = history.entries.front().map(|(_, text)| text.as_str());
        assert_eq!(first, Some("1"));
        assert_eq!(
            history.read(HistoryMove::Next).map(|entry| entry.text),
            Ok("19")
        );
        assert_eq!(
            history.read(HistoryMove::Next).map(|entry| entry.text),
            Ok("20")
        );
    }

    // A notice that pushes out the one that was read does not send the user to the other end.
    #[test]
    fn the_place_of_a_notice_that_left_is_before_the_first() {
        let mut history = NotificationHistory::default();
        for index in 1..=MAXIMUM_NOTIFICATIONS {
            push(&mut history, &index.to_string());
        }
        while history.read(HistoryMove::Previous).is_ok() {}
        push(&mut history, "21");
        let mut read = |movement| history.read(movement).map(|entry| entry.text.to_owned());
        assert_eq!(read(HistoryMove::Previous), Err(HistoryBoundary::First));
        assert_eq!(read(HistoryMove::Next).as_deref(), Ok("2"));
        assert_eq!(read(HistoryMove::Next).as_deref(), Ok("3"));
    }

    // The second notice was answered before the first one, which was being read.
    #[test]
    fn a_late_answer_takes_the_place_of_its_turn() {
        let mut history = NotificationHistory::default();
        let text = |name| {
            let mut phrase = NotificationText::new();
            let _ = phrase.write_str(name);
            phrase
        };
        history.remember(&text("second"), 2);
        assert_eq!(
            history.read(HistoryMove::Latest).map(|entry| entry.text),
            Ok("second")
        );
        history.remember(&text("first"), 1);
        assert_eq!(
            history.read(HistoryMove::Next).map(|entry| entry.text),
            Err(HistoryBoundary::Last)
        );
        assert_eq!(
            history.read(HistoryMove::Previous).map(|entry| entry.text),
            Ok("first")
        );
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
            .read(HistoryMove::Previous)
            .map(|entry| (entry.text, entry.position, entry.total));
        assert_eq!(previous, Ok(("primera", 2, 2)));
        assert!(matches!(
            history.toggle_list(),
            Err(HistoryBoundary::Closed)
        ));
        assert!(!history.stays_open(HistoryMove::Next));
        // the newest notice is read out of the list
        assert!(history.toggle_list().is_ok() && history.stays_open(HistoryMove::Previous));
        assert!(!history.stays_open(HistoryMove::Latest));
        assert!(!history.stays_open(HistoryMove::Next));
    }
}
