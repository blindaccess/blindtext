//! Read numeric signs independently of the amount grammar.

use std::fmt::{self, Write};

pub(crate) const MINUS_SIGN: &str = "−";

// Keep sign and magnitude separate while validating numeric formats.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sign {
    Absent,
    Positive,
    Negative,
}

impl Sign {
    // Consume a single leading sign, preserving the original magnitude bytes.
    pub(crate) fn split_sign(numerals: &[u8]) -> (Self, &[u8]) {
        match numerals {
            [b'+', tail @ ..] => (Self::Positive, tail),
            [b'-', tail @ ..] => (Self::Negative, tail),
            _ => numerals
                .strip_prefix(MINUS_SIGN.as_bytes())
                .map_or((Self::Absent, numerals), |tail| (Self::Negative, tail)),
        }
    }

    // Apply the sign without losing the minimum signed integer.
    pub(crate) fn signed_magnitude(self, magnitude: u64) -> Option<i64> {
        match self {
            Self::Negative => 0_i64.checked_sub_unsigned(magnitude),
            Self::Absent | Self::Positive => i64::try_from(magnitude).ok(),
        }
    }

    // Speak a validated sign before its magnitude.
    pub(crate) fn write_sign(self, destination: &mut impl Write) -> fmt::Result {
        match self {
            Self::Absent => Ok(()),
            Self::Positive => destination.write_str("más "),
            Self::Negative => destination.write_str("menos "),
        }
    }
}
