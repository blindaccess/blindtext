//! The phrase of the current cause that the voice engine has not yet accepted.
//!
//! When the engine returns `QueueFull` the phrase is not lost: it stays as the loop's single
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

/// A part of the pending text that may not be said later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingPart {
    /// The content of the field, which is only said while the field is public.
    Content,
    /// What other objects say of the focus, such as its label, while they are public.
    Related,
}

/// The loop's pending text: only one, that of the current cause.
#[derive(Debug, Default)]
pub struct PendingPhrase {
    pending: Option<Pending>,
    phrase: TextFixed<CAPACITY_TEXT>,
    /// Where the content of the field begins in the phrase. It is only said while the field is public.
    guarded_from: Option<usize>,
    /// Where the texts that come from other objects begin. They are only said while those are public.
    related_from: Option<usize>,
}

impl PendingPhrase {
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

    /// The engine did not accept the text: this cause stays pending, replacing the previous one.
    pub fn reject(&mut self, phrase: &str, cause: u32, (second_item, annotated): (bool, bool)) {
        self.phrase.clear();
        let _ = self.phrase.write_str(phrase);
        self.guarded_from = None;
        self.related_from = None;
        self.pending = Some(Pending {
            cause,
            second_item,
            annotated,
        });
    }

    /// Adds the content of the field after the pending text. Tells whether there was one.
    pub fn add_guarded(&mut self, phrase: &str) -> bool {
        if self.pending.is_some() {
            self.guarded_from.get_or_insert(self.phrase.len());
            let _ = write!(self.phrase, " {phrase}");
        }
        self.pending.is_some()
    }

    /// Adds what was learned of the same focus after its first part, which nobody has heard yet.
    pub fn add_continuation(&mut self, phrase: &str) {
        self.guarded_from.get_or_insert(self.phrase.len());
        self.related_from.get_or_insert(self.phrase.len());
        let _ = write!(self.phrase, ", {phrase}");
    }

    /// Adds a change of the focus after the pending text, which is the one that names it.
    pub fn add_change(&mut self, phrase: &str) {
        let _ = write!(self.phrase, ", {phrase}");
    }

    /// The pending text, if there is one, is all of this part.
    pub const fn mark(&mut self, part: PendingPart) {
        *self.start_of(part) = Some(0);
    }

    /// Tells whether some of the pending text is of this part.
    #[must_use]
    pub const fn has(&self, part: PendingPart) -> bool {
        let start = match part {
            PendingPart::Content => self.guarded_from,
            PendingPart::Related => self.related_from,
        };
        self.pending.is_some() && start.is_some()
    }

    // Where a part begins.
    const fn start_of(&mut self, part: PendingPart) -> &mut Option<usize> {
        match part {
            PendingPart::Content => &mut self.guarded_from,
            PendingPart::Related => &mut self.related_from,
        }
    }

    /// Leaves a part. What goes before it, such as the name of the field, still waits.
    pub fn drop_part(&mut self, part: PendingPart) {
        let Some(start) = self.start_of(part).take() else {
            return;
        };
        for other in [&mut self.guarded_from, &mut self.related_from] {
            other.take_if(|other| *other >= start);
        }
        let whole = std::mem::replace(&mut self.phrase, TextFixed::new());
        let _ = self
            .phrase
            .write_str(whole.as_str().get(..start).unwrap_or_default());
        if self.phrase.is_empty() {
            self.pending = None;
        }
    }

    /// Nothing is pending any more: the engine accepted it, or a new focus takes its place.
    pub fn take(&mut self) -> Option<Pending> {
        self.pending.take()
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
        assert!(!retry.add_guarded("Selected."));
        retry.reject("Search.", 1, (false, false));
        assert!(retry.add_guarded("Selected."));
        assert_eq!(retry.phrase(), "Search. Selected.");
    }

    // The answer of the application came before the voice had room for the name.
    #[test]
    fn a_continuation_goes_behind_its_first_part() {
        let mut retry = PendingPhrase::default();
        retry.reject("Mail, entry", 1, (false, false));
        retry.add_continuation("invalid, write it again");
        assert_eq!(retry.phrase(), "Mail, entry, invalid, write it again");
        retry.drop_part(PendingPart::Content);
        assert_eq!(retry.phrase(), "Mail, entry");
    }

    // The field turns out to be a password while its name and its selection wait.
    #[test]
    fn the_content_of_a_field_is_left_and_its_name_is_not() {
        let mut retry = PendingPhrase::default();
        retry.reject("Search.", 1, (false, false));
        assert!(!retry.has(PendingPart::Content));
        for text in ["secret", "secrets"] {
            assert!(retry.add_guarded(text));
        }
        assert!(retry.has(PendingPart::Content));
        retry.drop_part(PendingPart::Content);
        assert_eq!(retry.phrase(), "Search.");
        assert!(retry.pending().is_some() && !retry.has(PendingPart::Content));
        // a value or a selection by itself leaves nothing to say
        retry.reject("secret", 2, (false, false));
        retry.mark(PendingPart::Content);
        retry.drop_part(PendingPart::Content);
        assert_eq!((retry.pending(), retry.phrase()), (None, ""));
        // the next phrase does not take the mark
        retry.mark(PendingPart::Content);
        retry.reject("Accept", 3, (false, false));
        assert!(!retry.has(PendingPart::Content));
    }

    // The label of a field became private while the second part waited, alone or behind the first one.
    #[test]
    fn what_a_private_label_said_is_left() {
        let mut retry = PendingPhrase::default();
        retry.reject("Mail, entry", 1, (false, false));
        assert!(!retry.has(PendingPart::Related));
        retry.add_continuation("Secret label");
        assert!(retry.has(PendingPart::Related));
        retry.drop_part(PendingPart::Related);
        assert_eq!(retry.phrase(), "Mail, entry");
        assert!(
            retry.pending().is_some()
                && !retry.has(PendingPart::Related)
                && !retry.has(PendingPart::Content)
        );
        retry.reject("Secret label", 2, (true, true));
        retry.mark(PendingPart::Related);
        retry.drop_part(PendingPart::Related);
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
