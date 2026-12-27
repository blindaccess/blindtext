//! Percentage of the fundamental frequency the user requests for Daniela.

/// Daniela's pitch. 100 keeps the original voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DanielaPitch(u8);

impl DanielaPitch {
    /// Validates the adjustment range accepted by the reader.
    #[must_use]
    pub const fn new_item(percentage: u8) -> Option<Self> {
        if percentage >= 80 && percentage <= 125 {
            return Some(Self(percentage));
        }
        None
    }

    /// Percentage of the original fundamental frequency.
    #[must_use]
    pub const fn percentage(self) -> u8 {
        self.0
    }
}

impl Default for DanielaPitch {
    fn default() -> Self {
        Self(100)
    }
}
