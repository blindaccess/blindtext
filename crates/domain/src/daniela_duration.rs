//! Percentage of the temporal duration of Daniela's PCM.

/// Daniela's adjustment. 100 keeps the original value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DanielaDuration(u8);

impl DanielaDuration {
    /// Validates the adjustment range accepted by the reader.
    #[must_use]
    pub const fn new_item(percentage: u8) -> Option<Self> {
        if percentage >= 55 && percentage <= 150 {
            return Some(Self(percentage));
        }
        None
    }

    /// Percentage relative to the original value.
    #[must_use]
    pub const fn percentage(self) -> u8 {
        self.0
    }
}

impl Default for DanielaDuration {
    fn default() -> Self {
        Self(100)
    }
}
