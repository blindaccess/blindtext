//! What is selected in the focus, what of it the user has not heard yet, and what to ask again.
//!
//! The answers of an application may come late, empty or without the change that it has just told. These
//! pieces decide what that means. The caller asks, and says the result.

mod late_cursor;
mod memory;
mod questions;
mod selected_ranges;

pub use late_cursor::LateCursor;
pub use memory::{SelectionChange, SelectionMemory};
pub use questions::{Pending, SelectionQuestions, Sending};
pub use selected_ranges::SelectedRanges;

use domain::ChangeSelectionText;

/// Times that a question is asked again before the reader goes on without its answer.
const MAXIMUM_ATTEMPTS: u8 = 4;

/// What is said of a change of the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionNotice {
    Change(ChangeSelectionText),
    Fragments(u32),
    /// Selections of a document, which may go through several objects.
    InDocument(u32),
    /// Something was selected, and the application does not give what.
    Unread,
}

impl SelectionNotice {
    /// Tells what changed in a selection that goes into objects, whose characters were counted before.
    /// There is nothing to tell if they were empty and nobody said them.
    #[must_use]
    pub fn of_objects(current: SelectedRanges, counted: Option<usize>) -> Option<Self> {
        Some(match (current, counted) {
            (SelectedRanges::Nothing, Some(0)) => return None,
            (SelectedRanges::Nothing, Some(withdrawn)) => Self::Change(ChangeSelectionText {
                withdrawn,
                ..ChangeSelectionText::default()
            }),
            (SelectedRanges::Nothing, None) => Self::InDocument(0),
            (SelectedRanges::One(_), _) => Self::InDocument(1),
            (SelectedRanges::Several(quantity), _) => Self::Fragments(quantity),
        })
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // Characters that were said and are gone are told, and those that nobody said are not.
    #[test]
    fn a_selection_of_objects_that_was_never_said_is_not_told() {
        let gone = |counted| SelectionNotice::of_objects(SelectedRanges::Nothing, counted);
        assert_eq!(gone(Some(0)), None);
        assert_eq!(gone(None), Some(SelectionNotice::InDocument(0)));
        let Some(SelectionNotice::Change(change)) = gone(Some(7)) else {
            panic!("nothing was told");
        };
        assert_eq!((change.withdrawn, change.addition_items), (7, 0));
    }
}
