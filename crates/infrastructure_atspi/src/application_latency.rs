//! How an application responds to focus batches: counters, health and adapted deadline.

use std::time::{Duration, Instant};

use crate::deadline_adaptive::{EstimatorTimeout, LimitsTimeout};
use crate::health::{HealthApplication, StateHealth};

/// What was measured of a finished focus batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatchMeasured {
    /// How long the batch took.
    pub duration: Duration,
    /// Deadline the batch had.
    pub timeout_used: Duration,
    /// The batch exceeded its deadline.
    pub deadline_elapsed: bool,
    /// The batch made at least one trip. One without trips says nothing about the application.
    pub with_round_trips: bool,
}

/// Adds to the count of a session, which stays at its most instead of starting again.
pub(crate) const fn add_to(total: &mut u32, more: u32) {
    *total = total.saturating_add(more);
}

/// How an application responds.
#[derive(Clone, Debug)]
pub struct LatencyApplication {
    pub bus: String,
    pub lots: u32,
    /// Batches that passed the threshold.
    pub sluggish_items: u32,
    /// Batches that exceeded the deadline.
    pub expired_items: u32,
    pub worse: Duration,
    /// Batches that were not even attempted because the application had just expired one.
    pub skipped_cases: u32,
    /// Times the application gave signs of life again while marked as unresponsive.
    pub recoveries: u32,
    /// Deadline to be given to the next focus batch, according to its last batches (f06.034).
    pub timeout_next: Duration,
    pub(crate) health: HealthApplication,
    deadline: EstimatorTimeout,
}

impl LatencyApplication {
    /// An application with no history: its deadline is the ceiling.
    #[must_use]
    pub fn new(bus: &str, ceiling: Duration) -> Self {
        Self {
            bus: bus.to_owned(),
            lots: 0,
            sluggish_items: 0,
            expired_items: 0,
            worse: Duration::ZERO,
            skipped_cases: 0,
            recoveries: 0,
            timeout_next: ceiling,
            health: HealthApplication::new(),
            deadline: EstimatorTimeout::new(),
        }
    }

    /// The application expired a request and gave no further signs: it is skipped or is being
    /// tested.
    #[must_use]
    pub const fn without_response(&self) -> bool {
        self.health.flagged()
    }

    /// Estado a la hora `currently`.
    #[must_use]
    pub fn current_status(&self, currently: Instant) -> StateHealth {
        self.health.current_status(currently)
    }

    /// Records a batch: counters and the deadline of the next one. An expired batch counts with the
    /// deadline used.
    pub fn note_batch(
        &mut self,
        batch: BatchMeasured,
        threshold: Duration,
        limits: &LimitsTimeout,
    ) {
        add_to(&mut self.lots, 1);
        add_to(
            &mut self.sluggish_items,
            u32::from(batch.duration > threshold),
        );
        add_to(&mut self.expired_items, u32::from(batch.deadline_elapsed));
        self.worse = self.worse.max(batch.duration);
        if batch.deadline_elapsed {
            self.deadline.note_expired(batch.timeout_used);
        } else if batch.with_round_trips {
            self.deadline.note(batch.duration);
        }
        self.timeout_next = self.deadline.deadline(limits);
    }
}

#[cfg(test)]
mod test_suite {
    use super::{BatchMeasured, LatencyApplication, add_to};
    use crate::deadline_adaptive::LimitsTimeout;
    use std::time::Duration;

    const fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    const LIMITS: LimitsTimeout = LimitsTimeout {
        floor: ms(20),
        ceiling: ms(250),
        margin: 2,
    };

    fn quick(duration: Duration) -> BatchMeasured {
        BatchMeasured {
            duration,
            timeout_used: ms(250),
            deadline_elapsed: false,
            with_round_trips: true,
        }
    }

    #[test]
    fn new_application_uses_configured_ceiling() {
        assert_eq!(
            LatencyApplication::new(":1.1", ms(250)).timeout_next,
            ms(250)
        );
    }

    #[test]
    fn fast_batches_lower_timeout_without_crossing_floor() {
        let mut latency = LatencyApplication::new(":1.1", ms(250));
        latency.note_batch(quick(ms(15)), ms(100), &LIMITS);
        assert_eq!(latency.timeout_next, ms(30));
        for _ in 0..40 {
            latency.note_batch(quick(Duration::from_micros(200)), ms(100), &LIMITS);
        }
        assert_eq!(latency.timeout_next, ms(20));
        assert_eq!(latency.lots, 41);
    }

    #[test]
    fn batch_without_round_trips_does_not_shift_timeout() {
        let mut latency = LatencyApplication::new(":1.1", ms(250));
        let blank = BatchMeasured {
            with_round_trips: false,
            ..quick(Duration::ZERO)
        };
        latency.note_batch(blank, ms(100), &LIMITS);
        assert_eq!(latency.timeout_next, ms(250));
    }

    #[test]
    fn expired_batch_does_not_shorten_timeout() {
        let mut latency = LatencyApplication::new(":1.1", ms(250));
        latency.note_batch(quick(ms(10)), ms(100), &LIMITS);
        assert_eq!(latency.timeout_next, ms(20));
        let expired_item = BatchMeasured {
            deadline_elapsed: true,
            timeout_used: ms(20),
            ..quick(ms(20))
        };
        latency.note_batch(expired_item, ms(100), &LIMITS);
        assert_eq!(latency.timeout_next, ms(40));
        assert_eq!(latency.expired_items, 1);
    }

    // After a very long session the counts stay at their most, and the application is still a slow one.
    #[test]
    fn a_count_never_starts_again() {
        let mut application = LatencyApplication::new(":1.1", ms(150));
        application.lots = u32::MAX;
        application.sluggish_items = u32::MAX;
        let batch = BatchMeasured {
            duration: ms(90),
            timeout_used: ms(150),
            deadline_elapsed: false,
            with_round_trips: true,
        };
        application.note_batch(batch, ms(10), &LIMITS);
        let counts = (application.lots, application.sluggish_items);
        assert_eq!(counts, (u32::MAX, u32::MAX));
        let mut trips = u32::MAX - 1;
        add_to(&mut trips, 5);
        assert_eq!(trips, u32::MAX);
    }
}
