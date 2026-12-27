//! Valid percentage of a progress bar with known range.

/// Far more than what a division loses, and far less than what a bar can show.
const ROUNDING: f64 = 1e-9;

/// A percentage between zero and one hundred, with one hundred reserved for the real end.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProgressPercent(u8);

impl ProgressPercent {
    /// Converts a finite AT-SPI value and a non-empty range into a percentage.
    #[must_use]
    pub fn from_range(current: f64, minimum: f64, maximum: f64) -> Option<Self> {
        let width = maximum - minimum;
        if !current.is_finite() || !width.is_finite() || width <= 0.0 {
            return None;
        }
        if current >= maximum {
            return Some(Self(100));
        }
        // Neither 29 of 100 nor 0.29 of 1 gives exactly 29 in binary, so a trifle is forgiven.
        let percent = ((current.max(minimum) - minimum) / width * 100.0 + ROUNDING).min(99.0);
        // The validated range limits the conversion to the interval from zero to ninety-nine.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some(Self(percent as u8))
    }

    /// Returns the number presented to the user.
    #[must_use]
    pub const fn value(self) -> u8 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::ProgressPercent;

    #[test]
    fn uses_the_declared_range_and_reserves_one_hundred_for_completion() {
        assert_eq!(
            ProgressPercent::from_range(15.0, 10.0, 30.0).map(ProgressPercent::value),
            Some(25)
        );
        assert_eq!(
            ProgressPercent::from_range(29.999, 10.0, 30.0).map(ProgressPercent::value),
            Some(99)
        );
        assert_eq!(
            ProgressPercent::from_range(30.0, 10.0, 30.0).map(ProgressPercent::value),
            Some(100)
        );
        for percent in 1_u8..=100 {
            for maximum in [1.0, 100.0, 1_000.0] {
                let current = f64::from(percent) * maximum / 100.0;
                let said = |value| {
                    ProgressPercent::from_range(value, 0.0, maximum)
                        .unwrap()
                        .value()
                };
                assert_eq!(said(current), percent, "{percent} of {maximum}");
                assert_eq!(said(current - maximum * 1e-6), percent - 1);
            }
        }
        assert_eq!(ProgressPercent::from_range(1.0, 1.0, 1.0), None);
        assert_eq!(ProgressPercent::from_range(f64::NAN, 0.0, 1.0), None);
    }
}
