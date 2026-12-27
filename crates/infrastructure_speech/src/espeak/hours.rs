//! The worker's times per order: when it took the order, when it produced the first chunk with
//! signal, and when synthesis ended.
//!
//! They are stored in a fixed record per order, without allocating memory per focus: each slot has
//! the nanoseconds from the engine's base in three atomic counters and the order number. The loop
//! reads them once on close, converts them to its mark clock and prints them; a time that was not
//! noted stays empty. The record is reserved when the engine is created, never on the fast path.

use std::sync::atomic::{AtomicU64, Ordering, fence};
use std::time::{Duration, Instant};

use concurrency::ErrorCreationRing;

use super::{ErrorEngineSpeech, Shared};

/// A time not noted.
const WITHOUT_TIME: u64 = u64::MAX;

#[derive(Default)]
pub(super) struct MetricsSpeech {
    blocks: AtomicU64,
    blocks_in_zero: AtomicU64,
    pub(super) hits_cache: AtomicU64,
}

/// Which milestone of the order is noted.
#[derive(Clone, Copy)]
pub(super) enum Milestone {
    Taken,
    FirstPcm,
    End,
}

/// Tracking of the step from one order to the next: the last read delivered the first block of a
/// different order, and which order that was.
#[derive(Debug, Default)]
pub(super) struct Tracking {
    pub(super) new_instance: Option<(u64, concurrency::MarkGeneration)>,
    pub(super) last_entry: u64,
    pub(super) separate: bool,
}

/// The times of an order, relative to the process's monotonic clock.
#[derive(Clone, Copy, Debug)]
pub struct HoursSpeech {
    pub order: u64,
    pub taken: Option<Instant>,
    pub first_pcm: Option<Instant>,
    pub end_point: Option<Instant>,
}

/// The three times of an order in nanoseconds from the base.
#[derive(Debug, Default)]
pub(super) struct HoursOrder {
    /// It is odd while another order takes the slot, and then its data are not read.
    version: AtomicU64,
    order: AtomicU64,
    taken: AtomicU64,
    first_pcm: AtomicU64,
    end_point: AtomicU64,
}

impl HoursOrder {
    pub(super) fn new_instance() -> Self {
        Self {
            version: AtomicU64::new(0),
            order: AtomicU64::new(WITHOUT_TIME),
            taken: AtomicU64::new(WITHOUT_TIME),
            first_pcm: AtomicU64::new(WITHOUT_TIME),
            end_point: AtomicU64::new(WITHOUT_TIME),
        }
    }

    // Leave the slot without data for another order. Only the worker writes here.
    fn begin_order(&self, id: u64) {
        let version = self.version.load(Ordering::Relaxed);
        self.version
            .store(version.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        self.order.store(id, Ordering::Relaxed);
        for time in [&self.taken, &self.first_pcm, &self.end_point] {
            time.store(WITHOUT_TIME, Ordering::Relaxed);
        }
    }

    // Tell that the data of the slot belong to its order again.
    fn finish_order(&self) {
        let version = self.version.load(Ordering::Relaxed);
        self.version
            .store(version.wrapping_add(1), Ordering::Release);
    }

    // Copy the data of one order, unless the slot was changing its owner.
    fn read(&self, base: Instant) -> Option<HoursSpeech> {
        let version = self.version.load(Ordering::Acquire);
        let order = self.order.load(Ordering::Relaxed);
        let hours = HoursSpeech {
            order,
            taken: hour(self.taken.load(Ordering::Relaxed), base),
            first_pcm: hour(self.first_pcm.load(Ordering::Relaxed), base),
            end_point: hour(self.end_point.load(Ordering::Relaxed), base),
        };
        fence(Ordering::Acquire);
        let is_stable =
            version.is_multiple_of(2) && self.version.load(Ordering::Relaxed) == version;
        (is_stable && order != WITHOUT_TIME).then_some(hours)
    }
}

/// The fixed record of times, sized like the rest of the engine's slots.
pub(super) fn make(buffer_capacity: usize) -> Result<Box<[HoursOrder]>, ErrorEngineSpeech> {
    let mut hours = Vec::new();
    hours
        .try_reserve_exact(buffer_capacity)
        .map_err(|_| ErrorEngineSpeech::Ring(ErrorCreationRing::ReserveFailed))?;
    hours.resize_with(buffer_capacity, HoursOrder::new_instance);
    Ok(hours.into_boxed_slice())
}

impl Shared {
    /// Notes a block published by the worker and whether it is entirely zeros.
    pub(super) fn note_block(&self, in_zero: bool) {
        self.metrics.blocks.fetch_add(1, Ordering::Relaxed);
        if in_zero {
            self.metrics.blocks_in_zero.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Notes a time of the order, only the first time it occurs.
    pub(super) fn note_time(&self, id: u64, milestone: Milestone) {
        let Some(base) = self.base else {
            return;
        };
        let Some(slot_index) = self
            .hours
            .get(usize::try_from(id).unwrap_or(usize::MAX) % self.hours.len().max(1))
        else {
            return;
        };
        let nanos = u64::try_from(base.elapsed().as_nanos()).unwrap_or(u64::MAX);
        let counter = match milestone {
            Milestone::Taken => &slot_index.taken,
            Milestone::FirstPcm => &slot_index.first_pcm,
            Milestone::End => &slot_index.end_point,
        };
        // A place that another order used starts again.
        if slot_index.order.load(Ordering::Relaxed) != id {
            slot_index.begin_order(id);
            slot_index.finish_order();
        }
        let _ = counter.compare_exchange(WITHOUT_TIME, nanos, Ordering::Relaxed, Ordering::Relaxed);
    }
}

impl super::Espeak {
    /// The number of the last order the engine accepted; the next one it accepts gets the next
    /// number. Used to attribute each order's times to their cause.
    #[must_use]
    pub fn last_order(&self) -> u64 {
        self.last_entry
    }
}

/// All recorded times, sorted by order number; called on close, not on the fast path, so it may
/// allocate.
#[must_use]
pub fn hours_speech(engine: &super::Espeak) -> Vec<HoursSpeech> {
    let shared_value = &engine.shared_value;
    let Some(base) = shared_value.base else {
        return Vec::new();
    };
    let slots = shared_value.hours.iter();
    let mut hours: Vec<_> = slots.filter_map(|slot| slot.read(base)).collect();
    hours.sort_unstable_by_key(|hour| hour.order);
    hours
}

fn hour(nanos: u64, base: Instant) -> Option<Instant> {
    if nanos == WITHOUT_TIME {
        return None;
    }
    Some(base + Duration::from_nanos(nanos))
}

/// `true` if the consumer's last read began delivering samples from an order different from the
/// previous one; querying it clears it. The loop uses it to mark the first PCM of a focus
/// continuation.
#[must_use]
pub fn take_new_order(engine: &mut super::Espeak) -> bool {
    take_start_order(engine).is_some()
}

/// Blocks published by the worker and how many of them are entirely zeros.
#[must_use]
pub fn blocks_of_speech(engine: &super::Espeak) -> (u64, u64) {
    (
        engine.shared_value.metrics.blocks.load(Ordering::Relaxed),
        engine
            .shared_value
            .metrics
            .blocks_in_zero
            .load(Ordering::Relaxed),
    )
}

/// `false` if the engine still has an order to process or PCM to deliver. The voice of the loop
/// checks it so it doesn't sleep with a continuation already queued.
#[must_use]
pub fn without_activity(engine: &super::Espeak) -> bool {
    engine.without_activity()
}

/// Identity of the most recent start; query after each synthesis to observe all of them.
#[must_use]
pub fn take_start_order(engine: &mut super::Espeak) -> Option<u64> {
    let (id, epoch) = engine.tracking.new_instance.take()?;
    (engine.shared_value.current_state(epoch)
        && !engine.cutoff.stops(id)
        && !engine.shared_value.discarded(id))
    .then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    // While another order takes the slot, the times of the one before are not given to it.
    #[test]
    fn a_slot_that_changes_its_order_is_not_read() {
        let base = Instant::now();
        let slot = HoursOrder::new_instance();
        assert!(slot.read(base).is_none());
        slot.begin_order(3);
        slot.finish_order();
        slot.taken.store(40, Ordering::Relaxed);
        let hours = slot.read(base).unwrap();
        assert_eq!((hours.order, hours.taken), (3, hour(40, base)));
        slot.begin_order(67);
        assert!(slot.read(base).is_none());
        slot.finish_order();
        let hours = slot.read(base).unwrap();
        assert_eq!((hours.order, hours.taken), (67, None));
    }
}
