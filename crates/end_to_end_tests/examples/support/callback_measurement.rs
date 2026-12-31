//! rust interval between callbacks and positive control of the tool.
use std::cell::Cell;
use std::hint::black_box;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// The interval of a thread, with its ticket.
type Slot = Cell<Option<(usize, ManuallyDrop<ffi_linux::GuardCountThread>)>>;

// A destructor would be registered from the audio callback, so the slot cannot have one.
const _: () = assert!(!std::mem::needs_drop::<Slot>());

thread_local! {
    // None indicates that this thread does not own an interval from this helper.
    static INTERVAL_CALLBACK: Slot = const { Cell::new(None) };
}

static NEXT_TICKET: AtomicUsize = AtomicUsize::new(1);

// a single attempt: a collision or exhaustion invalidates the measurement.
fn reserve_ticket() -> Option<usize> {
    let ticket = NEXT_TICKET.load(Ordering::Relaxed);
    let following = ticket.checked_add(1)?;
    NEXT_TICKET
        .compare_exchange(ticket, following, Ordering::Relaxed, Ordering::Relaxed)
        .ok()
        .map(|_| ticket)
}

#[derive(Default)]
pub(crate) struct ResultMeasurement {
    pub reservations_rust: AtomicUsize,
    pub measurement_finished: AtomicBool,
    pub error_measurement: AtomicBool,
}

#[derive(Default)]
pub(crate) struct MeasurementCallback {
    calls: usize,
    asset_owner: Option<usize>,
}

// Stack guard of a callback: it only intervenes during unwind, not on normal return.
#[must_use]
pub(crate) struct GuardCallback {
    ticket: Option<usize>,
    _only_thread: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl Drop for GuardCallback {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            return;
        }
        let _ = INTERVAL_CALLBACK.try_with(|interval| {
            let current_item = interval.take();
            match current_item {
                Some((ticket, guard)) if Some(ticket) == self.ticket => {
                    drop(ManuallyDrop::into_inner(guard));
                }
                other_item => interval.set(other_item),
            }
        });
    }
}

// Starts the interval of this thread, unless someone else owns one.
fn start_interval() -> Option<usize> {
    let start = |interval: &Slot| {
        let previous = interval.take();
        if previous.is_some() {
            interval.set(previous);
            return None;
        }
        let ticket = reserve_ticket()?;
        let guard = ffi_linux::start_count_thread()?;
        interval.set(Some((ticket, ManuallyDrop::new(guard))));
        Some(ticket)
    };
    INTERVAL_CALLBACK.try_with(start).ok().flatten()
}

// Whether the interval of this thread is the one of the ticket.
fn owns_interval(ticket: usize) -> bool {
    let is_owner = |interval: &Slot| {
        let current = interval.take();
        let is_same = current
            .as_ref()
            .is_some_and(|(active, _)| *active == ticket);
        interval.set(current);
        is_same
    };
    INTERVAL_CALLBACK.try_with(is_owner).unwrap_or(false)
}

// Ends the interval of the ticket and gives its reservations; the one of someone else stays.
fn finish_interval(ticket: usize) -> Option<usize> {
    let finish = |interval: &Slot| match interval.take() {
        Some((active, guard)) if active == ticket => {
            Some(ManuallyDrop::into_inner(guard).complete())
        }
        other => {
            interval.set(other);
            None
        }
    };
    INTERVAL_CALLBACK.try_with(finish).ok().flatten()
}

impl MeasurementCallback {
    pub(crate) fn guard_unwind(&self) -> GuardCallback {
        GuardCallback {
            ticket: self.asset_owner,
            _only_thread: std::marker::PhantomData,
        }
    }

    /// Called at the beginning of each callback: the first one starts the interval, and the
    /// fourth one ends it.
    pub(crate) fn before_of_process(
        &mut self,
        outcome: &ResultMeasurement,
        positive: bool,
    ) -> GuardCallback {
        let mut guard_callback = self.guard_unwind();
        let is_right = match self.calls {
            0 => {
                self.asset_owner = start_interval();
                guard_callback.ticket = self.asset_owner;
                self.asset_owner.is_some()
            }
            1 | 2 => self.asset_owner.is_some_and(owns_interval),
            3 => self.finish(outcome),
            _ => true,
        };
        if !is_right {
            outcome.error_measurement.store(true, Ordering::Relaxed);
        }
        if self.calls == 3 {
            outcome.measurement_finished.store(true, Ordering::Release);
        }
        // do not contaminate someone else's interval if the start was rejected.
        if positive && self.calls == 0 && self.asset_owner.is_some() {
            drop(black_box(vec![0_u8; 4096]));
        }
        self.calls = self.calls.saturating_add(1);
        guard_callback
    }

    // Publishes the reservations of its own interval; false when it has none.
    fn finish(&mut self, outcome: &ResultMeasurement) -> bool {
        let reservations = self.asset_owner.take().and_then(finish_interval);
        if let Some(reservations) = reservations {
            outcome
                .reservations_rust
                .store(reservations, Ordering::Relaxed);
        }
        reservations.is_some()
    }
}
