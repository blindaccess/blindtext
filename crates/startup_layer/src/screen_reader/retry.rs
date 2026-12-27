//! The phrase of the current cause that the voice engine has not yet accepted.
//!
//! When the engine returns `ColaLlena` the phrase is not lost: it stays as the loop's single
//! pending item and is retried on the next pass, which the worker wakes when processing an order. A
//! new focus replaces the pending item: the last focus wins here too. The text is kept here, as the
//! loop writes other phrases in its buffer meanwhile.

use std::fmt::Write as _;

use domain::TextFixed;

/// The longest phrase that the loop writes, and that may have to wait for the voice. A line of a real
/// application fits with room to spare.
pub const CAPACITY_TEXT: usize = 4_096;

/// What the loop remembers of a text the engine rejected.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Pending {
    cause: u32,
    /// It is the second time: the first one has already been said.
    second_item: bool,
    /// the journal already has the phrase for this cause.
    annotated: bool,
}

impl Pending {
    /// The cause of the pending text.
    #[must_use]
    pub const fn cause(self) -> u32 {
        self.cause
    }

    /// `true` if the pending item is the second time.
    #[must_use]
    pub const fn second_item(self) -> bool {
        self.second_item
    }

    /// `true` if the journal already has the phrase of this cause.
    #[must_use]
    pub const fn annotated(self) -> bool {
        self.annotated
    }
}

/// The loop's pending text: only one, that of the current cause.
pub struct Retry {
    pending: Option<Pending>,
    phrase: TextFixed<CAPACITY_TEXT>,
}

impl Retry {
    /// No pending text.
    #[must_use]
    pub const fn new_item() -> Self {
        Self {
            pending: None,
            phrase: TextFixed::new_item(),
        }
    }

    /// The pending text, if any.
    #[must_use]
    pub const fn pending(&self) -> Option<Pending> {
        self.pending
    }

    /// The text of the pending phrase.
    #[must_use]
    pub fn phrase(&self) -> &str {
        self.phrase.as_str()
    }

    /// A new focus replaces what is pending and returns the phrase that is discarded.
    pub fn on_focus(&mut self) -> Option<Pending> {
        self.pending.take()
    }

    /// The engine did not accept the text: this cause stays pending, replacing the previous one.
    pub fn reject(&mut self, phrase: &str, cause: u32, (second_item, annotated): (bool, bool)) {
        self.phrase.clear();
        let _ = self.phrase.write_str(phrase);
        self.pending = Some(Pending {
            cause,
            second_item,
            annotated,
        });
    }

    /// Adds what goes after the pending text. Tells whether there was one.
    pub fn add(&mut self, phrase: &str) -> bool {
        if self.pending.is_some() {
            let _ = write!(self.phrase, " {phrase}");
        }
        self.pending.is_some()
    }

    /// The engine accepted the pending text.
    pub fn approve(&mut self) -> Option<Pending> {
        self.pending.take()
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn rejected_text_stays_pending_until_engine_accepts_it() {
        let mut retry = Retry::new_item();
        assert_eq!(retry.pending(), None);
        retry.reject("Accept", 1, (false, false));
        assert_eq!(retry.pending().map(Pending::cause), Some(1));
        retry.reject("Accept", 1, (false, false));
        // the loop may write another phrase before there is room
        assert_eq!(retry.phrase(), "Accept");
        assert_eq!(retry.approve().map(Pending::cause), Some(1));
        assert_eq!(retry.pending(), None);
    }

    // A field selects its text while its name still waits for the voice.
    #[test]
    fn what_goes_after_the_pending_text_waits_with_it() {
        let mut retry = Retry::new_item();
        assert!(!retry.add("Selected."));
        retry.reject("Search.", 1, (false, false));
        assert!(retry.add("Selected."));
        assert_eq!(retry.phrase(), "Search. Selected.");
    }

    #[test]
    fn new_focus_replaces_previous_pending_focus() {
        let mut retry = Retry::new_item();
        retry.reject("Accept", 1, (false, false));
        let discarded = retry.on_focus();
        assert_eq!(discarded.map(Pending::cause), Some(1));
        retry.reject("Accept", 2, (true, true));
        assert_eq!(
            retry.pending(),
            Some(Pending {
                cause: 2,
                second_item: true,
                annotated: true,
            })
        );
    }

    #[test]
    fn burst_keeps_only_latest_focus_pending() {
        let mut retry = Retry::new_item();
        let mut discarded_items = 0;
        for cause in 1..=100 {
            if retry.on_focus().is_some() {
                discarded_items += 1;
            }
            retry.reject("Accept", cause, (false, false));
        }
        // Each new focus discarded the previous one's pending item.
        assert_eq!(discarded_items, 99);
        assert_eq!(retry.pending().map(Pending::cause), Some(100));
        assert!(retry.approve().is_some());
    }

    #[test]
    fn pending_entry_keeps_second_status_and_annotation_state() {
        let mut retry = Retry::new_item();
        retry.reject("Accept", 7, (true, false));
        let pending = retry.pending().unwrap();
        assert!(pending.second_item());
        assert!(!pending.annotated());
        retry.reject("Accept", 7, (false, true));
        let pending = retry.pending().unwrap();
        assert!(!pending.second_item());
        assert!(pending.annotated());
    }
}
