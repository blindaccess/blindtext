//! The phrase of the current cause that the voice engine has not yet accepted.
//!
//! When the engine returns `QueueFull` the phrase is not lost: it stays as the loop's single
//! pending item and is retried on the next pass, which the worker wakes when processing an order. A
//! new focus replaces the pending item: the last focus wins here too. The text is kept here, as the
//! loop writes other phrases in its buffer meanwhile.

mod parts;

pub use parts::{PendingPart, PhraseParts};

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
#[derive(Debug, Default)]
pub struct PendingPhrase {
    pending: Option<Pending>,
    /// Its words. Without any of them nothing is pending.
    pub parts: PhraseParts,
    /// It is the first announcement of the control that has the focus.
    names_focus: bool,
    /// Its window was left, and nobody knows yet whether the user comes back.
    is_held: bool,
}

impl PendingPhrase {
    /// The pending text, if any.
    #[must_use]
    pub fn pending(&self) -> Option<Pending> {
        self.pending.filter(|_| self.parts.is_open())
    }

    /// The text of the pending phrase.
    #[must_use]
    pub fn phrase(&self) -> &str {
        self.parts.phrase()
    }

    /// The engine did not accept the text: this cause stays pending, replacing the previous one.
    pub fn reject(&mut self, phrase: &str, cause: u32, (second_item, annotated): (bool, bool)) {
        self.parts.open(phrase);
        (self.names_focus, self.is_held) = (false, false);
        self.pending = Some(Pending {
            cause,
            second_item,
            annotated,
        });
    }

    /// The pending text is the first one that the user will hear of the focus.
    pub fn mark_focus(&mut self) {
        self.names_focus = self.pending().is_some();
    }

    /// Tells whether the pending text, or the one that was just taken, names the focus for the first time.
    #[must_use]
    pub const fn names_focus(&self) -> bool {
        self.names_focus
    }

    /// Follows the window of the focus. A text that names a control waits while its window is left, and it
    /// goes away when another one takes its place.
    pub fn follow_window(&mut self, is_left: bool, is_replaced: bool) {
        if !self.names_focus {
            return;
        }
        self.is_held = is_left;
        if is_replaced {
            self.take();
        }
    }

    /// Tells whether the text can be offered to the voice now.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.pending().is_some() && !self.is_held
    }

    /// Nothing is pending any more: the engine accepted it, or a new focus takes its place.
    pub fn take(&mut self) -> Option<Pending> {
        let pending = self.pending();
        self.pending = None;
        self.parts.close();
        pending
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn rejected_text_stays_pending_until_engine_accepts_it() {
        let mut retry = PendingPhrase::default();
        assert_eq!(retry.pending(), None);
        retry.reject("Accept", 1, (false, false));
        assert_eq!(retry.pending().map(Pending::cause), Some(1));
        retry.reject("Accept", 1, (false, false));
        // the loop may write another phrase before there is room
        assert_eq!(retry.phrase(), "Accept");
        assert_eq!(retry.take().map(Pending::cause), Some(1));
        assert_eq!(retry.pending(), None);
    }

    // A field selects its text while its name still waits for the voice.
    #[test]
    fn what_goes_after_the_pending_text_waits_with_it() {
        let mut retry = PendingPhrase::default();
        assert!(!retry.parts.add_guarded("Selected."));
        retry.reject("Search.", 1, (false, false));
        assert!(retry.parts.add_guarded("Selected."));
        assert_eq!(retry.phrase(), "Search. Selected.");
    }

    // The window of a button is left before the voice takes its name. It is said if the user comes back, and
    // never in another window.
    #[test]
    fn the_name_of_a_control_stays_in_its_window() {
        let mut retry = PendingPhrase::default();
        retry.mark_focus();
        assert!(!retry.names_focus() && !retry.is_ready());
        retry.reject("Accept", 1, (false, false));
        // a change of state is not a new control
        retry.follow_window(true, true);
        assert!(retry.is_ready());
        retry.mark_focus();
        retry.follow_window(true, false);
        assert!(!retry.is_ready() && retry.pending().is_some());
        retry.follow_window(false, false);
        assert!(retry.is_ready() && retry.names_focus());
        retry.follow_window(true, true);
        assert_eq!(retry.pending(), None);
    }

    // The answer of the application came before the voice had room for the name.
    #[test]
    fn a_continuation_goes_behind_its_first_part() {
        let mut retry = PendingPhrase::default();
        retry.reject("Mail, entry", 1, (false, false));
        retry.parts.add_continuation("invalid, write it again");
        assert_eq!(retry.phrase(), "Mail, entry, invalid, write it again");
        retry.parts.drop_part(PendingPart::Content);
        assert_eq!(retry.phrase(), "Mail, entry");
    }

    // The field turns out to be a password while its name and its selection wait.
    #[test]
    fn the_content_of_a_field_is_left_and_its_name_is_not() {
        let mut retry = PendingPhrase::default();
        retry.reject("Search.", 1, (false, false));
        assert!(!retry.parts.has(PendingPart::Content));
        for text in ["secret", "secrets"] {
            assert!(retry.parts.add_guarded(text));
        }
        assert!(retry.parts.has(PendingPart::Content));
        retry.parts.drop_part(PendingPart::Content);
        assert_eq!(retry.phrase(), "Search.");
        assert!(retry.pending().is_some() && !retry.parts.has(PendingPart::Content));
        // a value or a selection by itself leaves nothing to say
        retry.reject("secret", 2, (false, false));
        retry.parts.mark(PendingPart::Content);
        retry.parts.drop_part(PendingPart::Content);
        assert_eq!((retry.pending(), retry.phrase()), (None, ""));
        // the next phrase does not take the mark
        retry.parts.mark(PendingPart::Content);
        retry.reject("Accept", 3, (false, false));
        assert!(!retry.parts.has(PendingPart::Content));
    }

    // A box is checked while its name and its label wait, and only the label turns out to be private.
    #[test]
    fn a_change_of_state_outlives_a_private_label() {
        let mut retry = PendingPhrase::default();
        retry.reject("News, checkbox", 1, (false, false));
        retry.parts.add_continuation("Secret label");
        retry.parts.add_change("checked");
        retry.parts.drop_part(PendingPart::Related);
        assert_eq!(retry.phrase(), "News, checkbox, checked");
        assert!(!retry.parts.has(PendingPart::Related) && !retry.parts.has(PendingPart::Content));
    }

    // Nobody hears a value that is another one by now, and what came after it is still said.
    #[test]
    fn an_old_value_is_left() {
        let mut retry = PendingPhrase::default();
        assert!(!retry.parts.drop_value());
        retry.reject("20", 1, (false, false));
        retry.parts.mark_value();
        assert!(retry.parts.drop_value() && retry.pending().is_none());
        retry.reject("20", 2, (false, false));
        assert!(!retry.parts.drop_value() && retry.pending().is_some());
        retry.parts.mark_value();
        retry.parts.add_change("disabled");
        assert!(retry.parts.drop_value() && !retry.parts.drop_value());
        assert_eq!(retry.phrase(), "disabled");
    }

    // The label of a field became private while the second part waited, alone or behind the first one.
    #[test]
    fn what_a_private_label_said_is_left() {
        let mut retry = PendingPhrase::default();
        retry.reject("Mail, entry", 1, (false, false));
        assert!(!retry.parts.has(PendingPart::Related));
        retry.parts.add_continuation("Secret label");
        assert!(retry.parts.has(PendingPart::Related));
        retry.parts.drop_part(PendingPart::Related);
        assert_eq!(retry.phrase(), "Mail, entry");
        assert!(
            retry.pending().is_some()
                && !retry.parts.has(PendingPart::Related)
                && !retry.parts.has(PendingPart::Content)
        );
        retry.reject("Secret label", 2, (true, true));
        retry.parts.mark(PendingPart::Related);
        retry.parts.drop_part(PendingPart::Related);
        assert_eq!((retry.pending(), retry.phrase()), (None, ""));
    }

    #[test]
    fn new_focus_replaces_previous_pending_focus() {
        let mut retry = PendingPhrase::default();
        retry.reject("Accept", 1, (false, false));
        let discarded = retry.take();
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
        let mut retry = PendingPhrase::default();
        let mut discarded_items = 0;
        for cause in 1..=100 {
            if retry.take().is_some() {
                discarded_items += 1;
            }
            retry.reject("Accept", cause, (false, false));
        }
        // Each new focus discarded the previous one's pending item.
        assert_eq!(discarded_items, 99);
        assert_eq!(retry.pending().map(Pending::cause), Some(100));
        assert!(retry.take().is_some());
    }

    #[test]
    fn pending_entry_keeps_second_status_and_annotation_state() {
        let mut retry = PendingPhrase::default();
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
