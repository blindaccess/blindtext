//! The links that a text has inside.

/// Zero-based index of a Hypertext link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexLink(i32);

impl IndexLink {
    /// The place of a link, which is never before the first one.
    #[must_use]
    pub const fn new(input_value: i32) -> Option<Self> {
        if input_value < 0 {
            None
        } else {
            Some(Self(input_value))
        }
    }

    /// The place, as the application counts it.
    #[must_use]
    pub const fn place(self) -> i32 {
        self.0
    }

    /// The link that comes after this one in the same text.
    #[must_use]
    pub fn following(self) -> Option<Self> {
        self.0.checked_add(1).map(Self)
    }
}
