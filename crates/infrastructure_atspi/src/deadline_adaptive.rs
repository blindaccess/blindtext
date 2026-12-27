//! Focus batch deadline adapted to each application (f06.034).
//!
//! A fixed, generous deadline protects against hung applications, but it makes a slow or dead
//! application cost the whole deadline at focus time. Here each application keeps its last batch
//! durations and proposes a deadline close to what it usually takes itself: the highest recent
//! value times a margin, bounded between a floor and a ceiling.
//!
//! Pure logic: it has no clock of its own and does not allocate memory. The window is a fixed-size
//! array.
//!
//! An expired batch is recorded with the deadline that was used, so that an application that became
//! slow does not shrink its deadline, but keeps it or enlarges it up to the ceiling.

use std::time::Duration;

/// Number of recent durations remembered per application.
pub const SAMPLES_PER_APPLICATION: usize = 32;

/// Bounds and margin of the proposed deadline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitsTimeout {
    /// Minimum deadline, even if the application responds faster.
    pub floor: Duration,
    /// Maximum deadline, and the one used without samples. If it is less than the floor, the
    /// ceiling wins.
    pub ceiling: Duration,
    /// Times the highest recent value is multiplied.
    pub margin: u32,
}

/// Window of the last batch durations of an application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EstimatorTimeout {
    samples: [Duration; SAMPLES_PER_APPLICATION],
    /// Position where the next sample is written.
    following: usize,
    /// Valid samples, until the window is full.
    quantity: usize,
}

impl Default for EstimatorTimeout {
    fn default() -> Self {
        Self::new_item()
    }
}

impl EstimatorTimeout {
    /// An estimator with no samples.
    #[must_use]
    pub const fn new_item() -> Self {
        Self {
            samples: [Duration::ZERO; SAMPLES_PER_APPLICATION],
            following: 0,
            quantity: 0,
        }
    }

    /// How many samples there are, up to [`SAMPLES_PER_APPLICATION`].
    #[must_use]
    pub const fn quantity(&self) -> usize {
        self.quantity
    }

    /// Records the duration of a batch finished on time. With the window full, it replaces the
    /// oldest one.
    pub const fn note(&mut self, duration: Duration) {
        self.samples[self.following] = duration;
        self.following = (self.following + 1) % SAMPLES_PER_APPLICATION;
        if self.quantity < SAMPLES_PER_APPLICATION {
            self.quantity += 1;
        }
    }

    /// Records an expired batch as a sample equal to the deadline that had been given.
    pub const fn note_expired(&mut self, timeout_used: Duration) {
        self.note(timeout_used);
    }

    /// The proposed deadline: the highest recent value times the margin, between the floor and the
    /// ceiling. With no samples it returns the ceiling.
    #[must_use]
    pub fn deadline(&self, limits: &LimitsTimeout) -> Duration {
        if self.quantity == 0 {
            return limits.ceiling;
        }
        let greater = self
            .samples
            .iter()
            .take(self.quantity)
            .copied()
            .max()
            .unwrap_or(Duration::ZERO);
        greater
            .saturating_mul(limits.margin)
            .max(limits.floor)
            .min(limits.ceiling)
    }
}

#[cfg(test)]
mod test_suite {
    use super::{EstimatorTimeout, LimitsTimeout, SAMPLES_PER_APPLICATION};
    use std::time::Duration;

    const fn ms(input_value: u64) -> Duration {
        Duration::from_millis(input_value)
    }

    const LIMITS: LimitsTimeout = LimitsTimeout {
        floor: ms(20),
        ceiling: ms(250),
        margin: 2,
    };

    #[test]
    fn no_samples_returns_ceiling() {
        assert_eq!(EstimatorTimeout::new_item().deadline(&LIMITS), ms(250));
    }

    #[test]
    fn timeout_uses_larger_value_plus_margin() {
        let mut estimator = EstimatorTimeout::new_item();
        for input_value in [10, 40, 25] {
            estimator.note(ms(input_value));
        }
        assert_eq!(estimator.deadline(&LIMITS), ms(80));
    }

    #[test]
    fn applies_margin() {
        let mut estimator = EstimatorTimeout::new_item();
        estimator.note(ms(30));
        let three = LimitsTimeout {
            margin: 3,
            ..LIMITS
        };
        assert_eq!(estimator.deadline(&three), ms(90));
    }

    #[test]
    fn stays_above_floor() {
        let mut estimator = EstimatorTimeout::new_item();
        estimator.note(Duration::from_micros(300));
        assert_eq!(estimator.deadline(&LIMITS), ms(20));
    }

    #[test]
    fn stays_below_ceiling() {
        let mut estimator = EstimatorTimeout::new_item();
        estimator.note(ms(200));
        assert_eq!(estimator.deadline(&LIMITS), ms(250));
    }

    #[test]
    fn ceiling_wins_when_floor_exceeds_it() {
        let mut estimator = EstimatorTimeout::new_item();
        estimator.note(ms(1));
        let distorted_items = LimitsTimeout {
            floor: ms(500),
            ..LIMITS
        };
        assert_eq!(estimator.deadline(&distorted_items), ms(250));
    }

    #[test]
    fn broken_window_discards_stale_state() {
        let mut estimator = EstimatorTimeout::new_item();
        estimator.note(ms(100));
        assert_eq!(estimator.deadline(&LIMITS), ms(200));
        for _ in 0..SAMPLES_PER_APPLICATION {
            estimator.note(ms(10));
        }
        assert_eq!(estimator.quantity(), SAMPLES_PER_APPLICATION);
        assert_eq!(estimator.deadline(&LIMITS), ms(20));
    }

    #[test]
    fn sample_shorter_than_window_does_not_evict_largest_value() {
        let mut estimator = EstimatorTimeout::new_item();
        estimator.note(ms(100));
        for _ in 0..SAMPLES_PER_APPLICATION - 1 {
            estimator.note(ms(10));
        }
        assert_eq!(estimator.deadline(&LIMITS), ms(200));
    }

    #[test]
    fn expired_batch_counts_toward_used_timeout_budget() {
        let mut estimator = EstimatorTimeout::new_item();
        for _ in 0..5 {
            estimator.note(ms(5));
        }
        assert_eq!(estimator.deadline(&LIMITS), ms(20));
        estimator.note_expired(ms(20));
        // 20 by 2: the deadline does not shrink, and it grows with each expiry up to the ceiling
        assert_eq!(estimator.deadline(&LIMITS), ms(40));
        estimator.note_expired(ms(40));
        estimator.note_expired(ms(80));
        estimator.note_expired(ms(160));
        assert_eq!(estimator.deadline(&LIMITS), ms(250));
    }

    #[test]
    fn recovered_application_returns_to_short_deadlines() {
        let mut estimator = EstimatorTimeout::new_item();
        estimator.note_expired(ms(250));
        assert_eq!(estimator.deadline(&LIMITS), ms(250));
        for _ in 0..SAMPLES_PER_APPLICATION {
            estimator.note(ms(8));
        }
        assert_eq!(estimator.deadline(&LIMITS), ms(20));
    }
}
