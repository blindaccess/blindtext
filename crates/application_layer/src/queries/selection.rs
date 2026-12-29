//! What is asked about a selection.

use domain::RangeText;

/// What is asked about the selection of an object.
#[derive(Clone, Copy)]
pub enum QuerySelectionText {
    DocumentText,
    Quantity,
    FirstRange,
    /// The text of a range as it is, with a mark in the place of each object.
    Content(RangeText),
    /// The text of a range. If it has objects, that of the whole selection, object by object.
    Selected {
        asked: RangeText,
        whole: RangeText,
    },
    /// The text of a selection, object by object.
    Objects(RangeText),
}

/// How that question goes.
pub enum StateSelectionText {
    InProgress,
    DocumentText(SelectionDocument),
    Quantity(u32),
    ValueRange(RangeText),
    Content,
    Unsuccessful,
}

/// The selection of a whole document, which may go through several objects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionDocument {
    WithoutCrossing,
    BetweenObjects { quantity: u32, signature: u64 },
}

impl SelectionDocument {
    /// How many parts of the selection go from one object to another.
    #[must_use]
    pub const fn quantity(self) -> u32 {
        match self {
            Self::WithoutCrossing => 0,
            Self::BetweenObjects { quantity, .. } => quantity,
        }
    }
}

/// How a selection that goes into objects differs from the one that was remembered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionDifference {
    Characters {
        added: usize,
        withdrawn: usize,
    },
    /// It has more than what can be followed.
    TooLong,
}
