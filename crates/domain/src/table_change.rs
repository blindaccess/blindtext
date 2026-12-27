//! Table fields whose changes can affect the reading focus.

/// Property of a table presented to the person walking through it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FieldTable {
    Title,
    Summary,
    HeaderRow,
    HeaderColumn,
    DescriptionRow,
    DescriptionColumn,
}

impl FieldTable {
    pub const ALL_MASCULINE: [Self; 6] = [
        Self::Title,
        Self::Summary,
        Self::HeaderRow,
        Self::HeaderColumn,
        Self::DescriptionRow,
        Self::DescriptionColumn,
    ];

    #[must_use]
    pub const fn item_index(self) -> usize {
        self as usize
    }

    #[must_use]
    pub const fn describe(self) -> bool {
        matches!(self, Self::DescriptionRow | Self::DescriptionColumn)
    }
}
