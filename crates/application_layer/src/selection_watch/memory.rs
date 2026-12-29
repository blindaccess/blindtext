//! What was selected in an object the last time that it was asked.

use domain::{ChangeSelectionText, ObjectId, RangeText};

use super::{MAXIMUM_ATTEMPTS, SelectedRanges};

/// The selection that the user knows, and the one before it while a change has not been said.
#[derive(Default)]
pub struct SelectionMemory {
    object: Option<ObjectId>,
    current: SelectedRanges,
    /// What was selected before a change that nobody has said, because its text is on its way.
    unsaid: Option<SelectedRanges>,
    /// Times that a new question took the place of that text.
    recalled: u8,
    /// The last key moves the cursor, so it did not type over a proposal.
    pub is_move: bool,
}

/// What an answer about the selection means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionChange {
    InObjects,
    Same,
    Several(u32),
    Range {
        change: ChangeSelectionText,
        previous: Option<RangeText>,
        /// What to keep while the text of the change is asked. Without it, the change is said at once.
        before: Option<SelectedRanges>,
    },
}

impl SelectionMemory {
    /// The object whose selection is known.
    #[must_use]
    pub const fn object(&self) -> Option<ObjectId> {
        self.object
    }

    /// Goes to another object, or to none, where nothing is known.
    pub const fn enter(&mut self, object: Option<ObjectId>) {
        self.object = object;
        self.forget();
    }

    /// Forgets what was selected when the selection loses its context.
    pub const fn forget(&mut self) {
        self.current = SelectedRanges::Nothing;
        self.settle();
    }

    /// The last change was said, or there is none.
    pub const fn settle(&mut self) {
        self.unsaid = None;
        self.recalled = 0;
    }

    /// The range that was selected in this object the last time that it was asked.
    #[must_use]
    pub fn known_range(&self, object: ObjectId) -> Option<RangeText> {
        self.current.range().filter(|_| self.object == Some(object))
    }

    /// Tells whether the focus had a selection, of one range or more, the last time that it was asked.
    #[must_use]
    pub fn is_known(&self, focus: Option<ObjectId>) -> bool {
        focus.is_some() && focus == self.object && self.current != SelectedRanges::Nothing
    }

    /// Takes what is selected now, and tells what changed. When the selection goes into objects, only
    /// their texts tell it.
    pub fn receive(&mut self, current: SelectedRanges, is_inside: bool) -> SelectionChange {
        let before = std::mem::replace(&mut self.current, current);
        // too many questions took the place of the text of a change, so it is said without it
        let without_text = self.unsaid.take();
        let can_wait = without_text.is_none();
        let before = without_text.unwrap_or(before);
        if is_inside {
            return SelectionChange::InObjects;
        }
        if before == current {
            self.settle();
            return SelectionChange::Same;
        }
        let previous = if !self.is_move && before.is_typed_through(current) {
            // typing over an inline completion: say what it still proposes
            SelectedRanges::Nothing
        } else {
            before
        };
        let is_several = |ranges| matches!(ranges, SelectedRanges::Several(_));
        if is_several(previous) || is_several(current) {
            return SelectionChange::Several(current.quantity());
        }
        let previous = previous.range();
        SelectionChange::Range {
            change: ChangeSelectionText::between(previous, current.range()),
            previous,
            before: can_wait.then_some(before),
        }
    }

    /// Keeps what was selected before a change until its text comes.
    pub const fn await_text(&mut self, before: SelectedRanges) {
        self.unsaid = Some(before);
    }

    /// Tells whether the text of a change is on its way.
    #[must_use]
    pub const fn awaits_text(&self) -> bool {
        self.unsaid.is_some()
    }

    /// A new question takes the place of the text of a change, so it has to find that change again.
    ///
    /// It ends even if the application moves its cursor with every answer: what was selected before is
    /// kept, and the change is said without its text.
    pub fn recall_unsaid(&mut self) {
        if self.recalled < MAXIMUM_ATTEMPTS
            && let Some(before) = self.unsaid.take()
        {
            self.current = before;
            self.recalled += 1;
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // A selection from one place to another, with the cursor at its end.
    fn one(start: usize, end: usize) -> SelectedRanges {
        SelectedRanges::One(RangeText::new(start, end, end).unwrap())
    }

    // The cursor moves while the text of a new selection is on its way.
    #[test]
    fn a_change_that_nobody_said_is_found_again() {
        let mut memory = SelectionMemory::default();
        let selected = one(0, 5);
        for _ in 0..MAXIMUM_ATTEMPTS {
            let SelectionChange::Range { before, change, .. } = memory.receive(selected, false)
            else {
                panic!("the change was not found");
            };
            assert_eq!(change.addition_items, 5);
            memory.await_text(before.unwrap());
            assert!(memory.awaits_text());
            memory.recall_unsaid();
        }
        // the last question keeps what was before, and its change is said without waiting for a text
        memory.receive(selected, false);
        memory.await_text(SelectedRanges::Nothing);
        memory.recall_unsaid();
        assert!(memory.awaits_text());
        let found = memory.receive(selected, false);
        assert!(matches!(found, SelectionChange::Range { before: None, .. }));
        // once it is said, another question does not say it again
        memory.settle();
        memory.recall_unsaid();
        assert_eq!(memory.receive(selected, false), SelectionChange::Same);
    }

    // A letter typed over a proposal says what is still proposed. An arrow says what was left.
    #[test]
    fn typing_over_a_proposal_says_what_is_left_of_it() {
        for (is_move, added, withdrawn) in [(false, 7, 0), (true, 0, 1)] {
            let mut memory = SelectionMemory::default();
            memory.receive(one(2, 10), false);
            memory.is_move = is_move;
            let SelectionChange::Range { change, .. } = memory.receive(one(3, 10), false) else {
                panic!("the change was not found");
            };
            assert_eq!(
                (change.addition_items, change.withdrawn),
                (added, withdrawn)
            );
        }
    }

    #[test]
    fn what_was_selected_belongs_to_its_object() {
        let object = ObjectId::new(3);
        let mut memory = SelectionMemory::default();
        memory.enter(object);
        assert!(!memory.is_known(object));
        let several = memory.receive(SelectedRanges::Several(2), false);
        assert_eq!(several, SelectionChange::Several(2));
        assert!(memory.is_known(object) && !memory.is_known(ObjectId::new(4)));
        assert!(memory.known_range(object.unwrap()).is_none());
        memory.receive(one(1, 4), false);
        assert!(memory.known_range(object.unwrap()).is_some());
        memory.enter(None);
        assert!(!memory.is_known(object) && !memory.is_known(None));
    }
}
