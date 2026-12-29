//! The ranges of a text that are selected.

use domain::RangeText;

/// How much is selected. The place of several ranges is not known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectedRanges {
    #[default]
    Nothing,
    One(RangeText),
    Several(u32),
}

impl SelectedRanges {
    /// The range, if there is only one.
    #[must_use]
    pub const fn range(self) -> Option<RangeText> {
        if let Self::One(range) = self {
            return Some(range);
        }
        None
    }

    // Tell whether the selection only lost its first character, as when typing over a proposal.
    pub(super) fn is_typed_through(self, current: Self) -> bool {
        let ranges = self.range().zip(current.range());
        ranges.is_some_and(|(former, current)| {
            !current.is_empty_value()
                && current.end_point() == former.end_point()
                && current.startup_state() == former.startup_state() + 1
        })
    }

    pub(super) const fn quantity(self) -> u32 {
        match self {
            Self::Nothing => 0,
            Self::One(_) => 1,
            Self::Several(quantity) => quantity,
        }
    }
}
