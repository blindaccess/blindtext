//! Percentage of Daniela's ONNX synthesis speed.

/// Daniela's adjustment. 100 keeps the original value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DanielaSpeed(u16);

impl DanielaSpeed {
    const MINIMUM: u16 = 50;
    const MAXIMUM: u16 = 300;

    /// Validates the adjustment range accepted by the reader.
    #[must_use]
    pub const fn new_item(percentage: u16) -> Option<Self> {
        if percentage >= Self::MINIMUM && percentage <= Self::MAXIMUM {
            return Some(Self(percentage));
        }
        None
    }

    /// Percentage relative to the original value.
    #[must_use]
    pub const fn percentage(self) -> u16 {
        self.0
    }

    /// The nearest speed that the model accepts.
    pub(crate) fn from_percentage(percentage: u16) -> Self {
        Self(percentage.clamp(Self::MINIMUM, Self::MAXIMUM))
    }
}

impl Default for DanielaSpeed {
    fn default() -> Self {
        Self(100)
    }
}
