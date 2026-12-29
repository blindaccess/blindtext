//! The changes that a page made at once, in the order in which they came.

use std::time::{Duration, Instant};

/// How long to wait for the rest of the changes that a page made at once. A browser reports them
/// in two or three milliseconds, and the reader may wake up after the first ones.
const BURST_PAUSE: Duration = Duration::from_millis(10);

/// The changes received so far, and when the last one came.
#[derive(Debug, Default)]
pub struct Arrivals {
    received: u64,
    last: Option<Instant>,
}

impl Arrivals {
    /// Notes a change, and gives its place among them.
    pub fn note(&mut self, now: Instant) -> u64 {
        self.last = Some(now);
        self.note_covered()
    }

    /// Notes a change that another one already has, so nobody waits for more after it.
    pub const fn note_covered(&mut self) -> u64 {
        self.received += 1;
        self.received
    }

    /// The place of the last change.
    #[must_use]
    pub const fn last_place(&self) -> u64 {
        self.received
    }

    /// Tells whether no more changes are expected with the last one.
    #[must_use]
    pub fn are_over(&self, now: Instant) -> bool {
        self.end().is_none_or(|end| now >= end)
    }

    /// When a phrase that may wait until then has to be looked at again.
    #[must_use]
    pub fn look_before(&self, limit: Instant, now: Instant) -> Instant {
        let burst = self.end().filter(|end| *end > now);
        burst.map_or(limit, |end| end.min(limit))
    }

    fn end(&self) -> Option<Instant> {
        self.last.map(|last| last + BURST_PAUSE)
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // A page tells of three paragraphs one after another, and the text of one of them comes apart.
    #[test]
    fn a_burst_is_over_a_moment_after_its_last_change() {
        let start = Instant::now();
        let after = |milliseconds| start + Duration::from_millis(milliseconds);
        let mut arrivals = Arrivals::default();
        assert!(arrivals.are_over(start));
        let places = [0, 1, 3].map(|when| arrivals.note(after(when)));
        assert_eq!((places, arrivals.note_covered()), ([1, 2, 3], 4));
        assert_eq!(arrivals.last_place(), 4);
        assert!(!arrivals.are_over(after(12)) && arrivals.are_over(after(13)));
        // a phrase is looked at when the burst ends, unless it cannot wait so long
        assert_eq!(arrivals.look_before(after(250), after(5)), after(13));
        assert_eq!(arrivals.look_before(after(8), after(5)), after(8));
        assert_eq!(arrivals.look_before(after(250), after(13)), after(250));
    }
}
