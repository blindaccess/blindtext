//! what the audio callback counts about itself: how many times it ran, what it copied and what it
//! discarded, and the cycle sizes that pipewire gave it.
//!
//! everything is atomic with relaxed ordering and exclusive writing by the callback: no allocation
//! or locks. the loop reads them on close, when the stream has already stopped.

use std::sync::atomic::{AtomicU64, Ordering};

use infrastructure_audio::SummaryAudio;

/// the counters shared between the callback (which writes) and the close (which reads).
pub struct CountersAudio {
    callbacks: AtomicU64,
    copied_items: AtomicU64,
    dropped_items: AtomicU64,
    partial_items: AtomicU64,
    empty_after_data: AtomicU64,
    cycle_minimum: AtomicU64,
    cycle_maximum: AtomicU64,
}

/// what was counted, for printing.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SnapshotAudio {
    /// times the callback ran.
    pub callbacks: u64,
    /// current samples it copied to the graph buffer.
    pub copied_items: u64,
    /// stale samples it skipped (cut audio that was already in the ring).
    pub dropped_items: u64,
    /// callbacks that copied samples but did not fill the output: the end of each phrase, and also
    /// a sub-run if the ring emptied in the middle of one.
    pub partial_items: u64,
    /// callbacks with no current samples right after another one that did copy them: a phrase that
    /// ended or, if there are more than phrases, a sub-run.
    pub empty_after_data: u64,
    /// the smallest cycle it received, in output frames (zero if it did not run).
    pub cycle_minimum: u64,
    /// the largest cycle it received, in output frames.
    pub cycle_maximum: u64,
}

impl Default for CountersAudio {
    fn default() -> Self {
        Self::new()
    }
}

impl CountersAudio {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            callbacks: AtomicU64::new(0),
            copied_items: AtomicU64::new(0),
            dropped_items: AtomicU64::new(0),
            partial_items: AtomicU64::new(0),
            empty_after_data: AtomicU64::new(0),
            cycle_minimum: AtomicU64::new(u64::MAX),
            cycle_maximum: AtomicU64::new(0),
        }
    }

    /// records a callback. `after_data` says whether the previous one copied samples; the callback
    /// carries it.
    pub fn note(&self, cycle: usize, summary: SummaryAudio, after_data: bool) {
        let cycle = u64::try_from(cycle).unwrap_or(u64::MAX);
        let copied_items = u64::try_from(summary.copied_items).unwrap_or(u64::MAX);
        let dropped_items = u64::try_from(summary.dropped_items).unwrap_or(u64::MAX);
        self.callbacks.fetch_add(1, Ordering::Relaxed);
        self.copied_items.fetch_add(copied_items, Ordering::Relaxed);
        self.dropped_items
            .fetch_add(dropped_items, Ordering::Relaxed);
        self.cycle_minimum.fetch_min(cycle, Ordering::Relaxed);
        self.cycle_maximum.fetch_max(cycle, Ordering::Relaxed);
        if copied_items > 0 && copied_items < cycle {
            self.partial_items.fetch_add(1, Ordering::Relaxed);
        }
        if copied_items == 0 && after_data {
            self.empty_after_data.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// reads everything counted.
    #[must_use]
    pub fn state_snapshot(&self) -> SnapshotAudio {
        let minimum = self.cycle_minimum.load(Ordering::Relaxed);
        SnapshotAudio {
            callbacks: self.callbacks.load(Ordering::Relaxed),
            copied_items: self.copied_items.load(Ordering::Relaxed),
            dropped_items: self.dropped_items.load(Ordering::Relaxed),
            partial_items: self.partial_items.load(Ordering::Relaxed),
            empty_after_data: self.empty_after_data.load(Ordering::Relaxed),
            cycle_minimum: if minimum == u64::MAX { 0 } else { minimum },
            cycle_maximum: self.cycle_maximum.load(Ordering::Relaxed),
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn summary(copied_items: usize, dropped_items: usize) -> SummaryAudio {
        SummaryAudio {
            copied_items,
            dropped_items,
            disconnected: false,
            first_no_null: None,
            generation_changed: false,
        }
    }

    #[test]
    fn counts_cycles_copies_discards_and_partials() {
        let counters = CountersAudio::new();
        assert_eq!(counters.state_snapshot(), SnapshotAudio::default());
        counters.note(470, summary(470, 0), false);
        counters.note(480, summary(100, 128), true);
        counters.note(470, summary(0, 0), true);
        counters.note(470, summary(0, 0), false);
        let fetched_value = counters.state_snapshot();
        assert_eq!(fetched_value.callbacks, 4);
        assert_eq!(fetched_value.copied_items, 570);
        assert_eq!(fetched_value.dropped_items, 128);
        assert_eq!(fetched_value.partial_items, 1);
        assert_eq!(fetched_value.empty_after_data, 1);
        assert_eq!(
            (fetched_value.cycle_minimum, fetched_value.cycle_maximum),
            (470, 480)
        );
    }
}
