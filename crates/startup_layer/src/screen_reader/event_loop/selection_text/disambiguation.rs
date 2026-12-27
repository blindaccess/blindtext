//! Focus selection state and how it changes when typing over a suggestion.

use domain::RangeText;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Disambiguation {
    #[default]
    NoSelection,
    ValueRange(RangeText),
    Various(u32),
}

impl Disambiguation {
    pub(super) fn range_extent(self) -> Option<RangeText> {
        if let Self::ValueRange(range_extent) = self {
            return Some(range_extent);
        }
        None
    }

    pub(super) fn quantity(self) -> u32 {
        match self {
            Self::NoSelection => 0,
            Self::ValueRange(_) => 1,
            Self::Various(quantity) => quantity,
        }
    }
}

// Say whether the selection only lost its first character, as when typing over a proposal.
pub(super) fn typed_through(previous: Disambiguation, current_item: Disambiguation) -> bool {
    previous
        .range_extent()
        .zip(current_item.range_extent())
        .is_some_and(|(former, current)| {
            !current.is_empty_value()
                && current.end_point() == former.end_point()
                && current.startup_state() == former.startup_state() + 1
        })
}
