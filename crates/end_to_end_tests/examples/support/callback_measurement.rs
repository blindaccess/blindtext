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

impl MeasurementCallback {
    pub(crate) fn guard_unwind(&self) -> GuardCallback {
        GuardCallback {
            ticket: self.asset_owner,
            _only_thread: std::marker::PhantomData,
        }
    }

    pub(crate) fn before_of_process(
        &mut self,
        outcome: &ResultMeasurement,
        positive: bool,
    ) -> GuardCallback {
        let mut guard_callback = GuardCallback {
            ticket: self.asset_owner,
            _only_thread: std::marker::PhantomData,
        };
        match self.calls {
            0 => {
                self.asset_owner = INTERVAL_CALLBACK
                    .try_with(|interval| {
                        let previous = interval.take();
                        if previous.is_some() {
                            interval.set(previous);
                            return None;
                        }
                        let ticket = reserve_ticket()?;
                        let guard = ffi_linux::start_count_thread()?;
                        interval.set(Some((ticket, ManuallyDrop::new(guard))));
                        guard_callback.ticket = Some(ticket);
                        Some(ticket)
                    })
                    .ok()
                    .flatten();
                if self.asset_owner.is_none() {
                    outcome.error_measurement.store(true, Ordering::Relaxed);
                }
            }
            1 | 2 => {
                let continues_in_the_thread = self.asset_owner.is_some_and(|ticket| {
                    INTERVAL_CALLBACK
                        .try_with(|interval| {
                            let current_item = interval.take();
                            let coincides = current_item
                                .as_ref()
                                .is_some_and(|(active_state, _)| *active_state == ticket);
                            interval.set(current_item);
                            coincides
                        })
                        .unwrap_or(false)
                });
                if !continues_in_the_thread {
                    outcome.error_measurement.store(true, Ordering::Relaxed);
                }
            }
            3 => {
                let reservations = self.asset_owner.take().and_then(|ticket| {
                    INTERVAL_CALLBACK
                        .try_with(|interval| {
                            let current_item = interval.take();
                            match current_item {
                                Some((active_state, guard)) if active_state == ticket => {
                                    Some(ManuallyDrop::into_inner(guard).complete())
                                }
                                other_item => {
                                    interval.set(other_item);
                                    None
                                }
                            }
                        })
                        .ok()
                        .flatten()
                });
                match reservations {
                    Some(reservations) => outcome
                        .reservations_rust
                        .store(reservations, Ordering::Relaxed),
                    None => outcome.error_measurement.store(true, Ordering::Relaxed),
                }
                outcome.measurement_finished.store(true, Ordering::Release);
            }
            _ => {}
        }
        // do not contaminate someone else's interval if the start was rejected.
        if positive && self.calls == 0 && self.asset_owner.is_some() {
            let booking = black_box(vec![0_u8; 4096]);
            black_box(&booking);
            drop(booking);
        }
        self.calls = self.calls.saturating_add(1);
        guard_callback
    }
}
