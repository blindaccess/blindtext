//! optional allocator to measure reserves in the current thread.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::marker::PhantomData;
use std::rc::Rc;

struct StateThread {
    measuring: Cell<bool>,
    reservations: Cell<usize>,
    generation: Cell<u64>,
    /// How many `count_reservations` are running: they count whatever happens to the interval.
    scopes: Cell<usize>,
}

impl StateThread {
    const fn new() -> Self {
        Self {
            measuring: Cell::new(false),
            reservations: Cell::new(0),
            generation: Cell::new(0),
            scopes: Cell::new(0),
        }
    }
}

std::thread_local! {
    static STATE_THREAD: StateThread = const { StateThread::new() };
}

/// allocator that delegates to `System` and counts the reserves of the measured thread.
pub struct AllocatorCounter;

// SAFETY: `GlobalAlloc` requires returning blocks with the size and alignment of the requested
// layout, or null, and that `dealloc` and `realloc` receive live blocks of this same allocator with
// their original layout. this type does not manage its own memory: each method returns exactly what
// `System` returns for the same arguments, so it inherits those guarantees. the only thing it adds
// is `register_reserve`, which touches `Cell` cells of a `thread_local` with `const`
// initialization and no destructor; for that reason it does not reserve memory nor re-enter this
// allocator.
unsafe impl GlobalAlloc for AllocatorCounter {
    // SAFETY: the signature repeats that of `GlobalAlloc::alloc`; the caller's condition is
    // transferred to the internal block, which explains why `System` receives it fulfilled.
    unsafe fn alloc(&self, design: Layout) -> *mut u8 {
        // SAFETY: `GlobalAlloc::alloc` requires the caller to pass a layout with non-zero size, and
        // that is the only requirement of `System.alloc`; the layout arrives unchanged.
        let pointer = unsafe { System.alloc(design) };
        if !pointer.is_null() {
            register_reserve();
        }
        pointer
    }

    // SAFETY: the signature repeats that of `GlobalAlloc::alloc_zeroed`; the caller's condition is
    // transferred to the internal block.
    unsafe fn alloc_zeroed(&self, design: Layout) -> *mut u8 {
        // SAFETY: `GlobalAlloc::alloc_zeroed` requires the caller to pass a layout with non-zero
        // size, which is the requirement of `System.alloc_zeroed`; the layout arrives unchanged.
        let pointer = unsafe { System.alloc_zeroed(design) };
        if !pointer.is_null() {
            register_reserve();
        }
        pointer
    }

    // SAFETY: the signature repeats that of `GlobalAlloc::dealloc`; the caller's condition is
    // transferred to the internal block.
    unsafe fn dealloc(&self, pointer: *mut u8, design: Layout) {
        // SAFETY: `GlobalAlloc::dealloc` requires the caller to pass a block that this allocator
        // reserved and that is still alive, with the same layout as that reservation. since every
        // reservation came from `System` with that layout, the block is alive in `System` and is
        // freed with the same data.
        unsafe { System.dealloc(pointer, design) };
    }

    // SAFETY: the signature repeats that of `GlobalAlloc::realloc`; the caller's conditions pass to
    // the internal block.
    unsafe fn realloc(&self, pointer: *mut u8, design: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: `GlobalAlloc::realloc` requires the caller to pass a live block from this
        // allocator with its original layout, a `new_size` greater than zero, and such that,
        // rounded up to a multiple of `design.align()`, it does not exceed `isize::MAX`. These are
        // the same conditions as `System.realloc`, and the three arguments arrive unchanged.
        let new_pointer = unsafe { System.realloc(pointer, design, new_size) };
        if !new_pointer.is_null() {
            register_reserve();
        }
        new_pointer
    }
}

fn register_reserve() {
    let _ = STATE_THREAD.try_with(|current_status| {
        if current_status.measuring.get() || current_status.scopes.get() > 0 {
            current_status
                .reservations
                .set(current_status.reservations.get().wrapping_add(1));
        }
    });
}

/// Guard for an interval on the current thread. It closes automatically on `drop`, even during
/// unwind. It cannot be sent or shared between threads.
///
/// It exists, and it can neither be sent nor shared:
///
/// ```
/// fn require<T>() {}
/// require::<ffi_linux::GuardCountThread>();
/// ```
/// ```compile_fail,E0277
/// fn require<T: Send>() {}
/// require::<ffi_linux::GuardCountThread>();
/// ```
/// ```compile_fail,E0277
/// fn require<T: Sync>() {}
/// require::<ffi_linux::GuardCountThread>();
/// ```
#[must_use]
pub struct GuardCountThread {
    /// What the thread had counted before; the counter never goes back.
    before: usize,
    _only_thread: PhantomData<Rc<()>>,
}

impl GuardCountThread {
    /// Closes the interval and returns the successful reservations.
    #[must_use]
    pub fn complete(self) -> usize {
        let reservations = STATE_THREAD.with(|current_status| current_status.reservations.get());
        let before = self.before;
        drop(self);
        reservations.wrapping_sub(before)
    }
}

impl Drop for GuardCountThread {
    fn drop(&mut self) {
        let _ = STATE_THREAD.try_with(|current_status| {
            current_status.measuring.set(false);
            current_status
                .generation
                .set(current_status.generation.get().saturating_add(1));
        });
    }
}

/// Starts an interval on the current thread. If another one is active or the generation is
/// exhausted, returns `None` without altering its counter.
#[must_use]
pub fn start_count_thread() -> Option<GuardCountThread> {
    STATE_THREAD.with(|current_status| {
        if current_status.measuring.get() || current_status.generation.get() == u64::MAX {
            None
        } else {
            current_status
                .generation
                .set(current_status.generation.get() + 1);
            current_status.measuring.set(true);
            Some(GuardCountThread {
                before: current_status.reservations.get(),
                _only_thread: PhantomData,
            })
        }
    })
}

/// Runs an operation and returns its result along with the successful reservations of the current
/// thread.
///
/// The binary must install [`AllocatorCounter`] with `#[global_allocator]` to observe them. Nested
/// calls return the delta of their own scope and also add to the total of the outer scope. Work on
/// other threads is not counted.
#[must_use]
pub fn count_reservations<T>(operation: impl FnOnce() -> T) -> (T, usize) {
    let (startup_state, active_previous, generation) = STATE_THREAD.with(|current_status| {
        current_status.scopes.set(current_status.scopes.get() + 1);
        (
            current_status.reservations.get(),
            current_status.measuring.replace(true),
            current_status.generation.get(),
        )
    });
    let guard = GuardMeasurement {
        active_previous,
        generation,
        _only_thread: PhantomData,
    };

    let outcome = operation();
    drop(guard);
    let reservations = STATE_THREAD.with(|current_status| {
        current_status
            .reservations
            .get()
            .wrapping_sub(startup_state)
    });
    (outcome, reservations)
}

struct GuardMeasurement {
    active_previous: bool,
    generation: u64,
    _only_thread: PhantomData<Rc<()>>,
}

impl Drop for GuardMeasurement {
    fn drop(&mut self) {
        let _ = STATE_THREAD.try_with(|current_status| {
            current_status.scopes.set(current_status.scopes.get() - 1);
            if current_status.generation.get() == self.generation {
                current_status.measuring.set(self.active_previous);
            }
        });
    }
}

#[cfg(test)]
#[global_allocator]
static ALLOCATOR_TESTS: AllocatorCounter = AllocatorCounter;

#[cfg(test)]
#[allow(clippy::expect_used)]
mod test_suite {
    use std::alloc::{GlobalAlloc, Layout};
    use std::hint::black_box;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::{count_reservations, start_count_thread};

    #[test]
    fn counts_box_and_vec_reservations() {
        let ((), reservations) = count_reservations(|| {
            let bounding_box = Box::new(29_u64);
            let mut input_values = Vec::with_capacity(1);
            for number in [*bounding_box, *bounding_box + 1] {
                input_values.push(number);
            }
            black_box((&bounding_box, &input_values));
        });

        assert_eq!(reservations, 3);
    }

    #[test]
    fn counts_successful_alloc_zeroed_and_realloc() {
        let allocator = super::AllocatorCounter;
        let ((), reservations) = count_reservations(|| {
            let design_initial = Layout::new::<u64>();
            // SAFETY: `design_initial` measures 8 bytes, nonzero, and the allocation is freed with
            // this allocator.
            let pointer = unsafe { allocator.alloc_zeroed(design_initial) };
            assert!(!pointer.is_null());

            // SAFETY: the pointer is live and comes from this allocator with `design_initial`; the
            // new size is 16, greater than zero and well below `isize::MAX` after rounding to 8.
            let pointer_new = unsafe {
                allocator.realloc(pointer, design_initial, std::mem::size_of::<[u64; 2]>())
            };
            if pointer_new.is_null() {
                // SAFETY: if `realloc` fails, the original allocation remains live with its layout.
                unsafe { allocator.dealloc(pointer, design_initial) };
                panic!("la reserva de prueba no pudo crecer");
            }
            black_box(pointer_new);

            // SAFETY: `realloc` succeeded and the current size corresponds to two `u64`.
            unsafe { allocator.dealloc(pointer_new, Layout::new::<[u64; 2]>()) };
        });

        assert_eq!(reservations, 2);
    }

    #[test]
    fn does_not_count_other_thread_allocations() {
        let launch = Arc::new(AtomicBool::new(false));
        let complete = Arc::new(AtomicBool::new(false));
        let start_worker = Arc::clone(&launch);
        let finish_worker = Arc::clone(&complete);
        let worker = std::thread::spawn(move || {
            while !start_worker.load(Ordering::Acquire) {
                std::hint::spin_loop();
            }
            let bounding_box = Box::new(31_u64);
            black_box(&bounding_box);
            finish_worker.store(true, Ordering::Release);
        });

        let ((), reservations) = count_reservations(|| {
            launch.store(true, Ordering::Release);
            while !complete.load(Ordering::Acquire) {
                std::hint::spin_loop();
            }
        });

        assert!(worker.join().is_ok());
        assert_eq!(reservations, 0);
    }

    #[test]
    fn nested_count_restores_state_after_panic() {
        let ((), reservations_external) = count_reservations(|| {
            let (_, reservations_internal) = count_reservations(|| Box::new(37_u64));
            assert_eq!(reservations_internal, 1);
            black_box(Box::new(41_u64));
        });
        assert_eq!(reservations_external, 2);

        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = count_reservations(|| panic!("fallo de prueba"));
        }));
        assert!(outcome.is_err());
        // a count that had not ended would refuse an interval of its own
        let guard = start_count_thread().expect("the panic ended its count");
        assert_eq!(guard.complete(), 0);

        let (_, reservations_after) = count_reservations(|| black_box(Box::new(43_u64)));
        assert_eq!(reservations_after, 1);
    }

    #[test]
    fn interval_counts_successful_reservation() {
        let guard = start_count_thread().expect("intervalo disponible");
        let bounding_box = Box::new(47_u64);
        black_box(&bounding_box);
        assert_eq!(guard.complete(), 1);
    }

    #[test]
    fn unreserved_interval_returns_zero() {
        let guard = start_count_thread().expect("intervalo disponible");
        assert_eq!(guard.complete(), 0);
    }

    #[test]
    fn nested_count_start_does_not_reset_outer_total() {
        let ((), reservations_external) = count_reservations(|| {
            black_box(Box::new(53_u64));
            assert!(start_count_thread().is_none());
            black_box(Box::new(59_u64));
        });

        assert_eq!(reservations_external, 2);
    }

    #[test]
    fn nested_scope_counts_without_closing_outer_interval() {
        let guard = start_count_thread().expect("intervalo disponible");
        black_box(Box::new(61_u64));
        let (_, internal_items) = count_reservations(|| black_box(Box::new(63_u64)));
        black_box(Box::new(65_u64));
        assert_eq!(internal_items, 1);
        assert_eq!(guard.complete(), 3);
    }

    #[test]
    fn interval_closes_during_panic() {
        let crash = std::panic::catch_unwind(|| {
            let _guard = start_count_thread().expect("intervalo disponible");
            panic!("unwind de prueba");
        });
        assert!(crash.is_err());
        let guard = start_count_thread().expect("el unwind cerró el intervalo");
        black_box(Box::new(67_u64));
        assert_eq!(guard.complete(), 1);
    }

    #[test]
    fn ending_interval_inside_nested_count_does_not_restart_thread() {
        let guard = start_count_thread().expect("intervalo disponible");
        let ((), reservations) = count_reservations(|| {
            black_box(Box::new(71_u64));
            assert_eq!(guard.complete(), 1);
            // the rest of the operation is still counted
            black_box(Box::new(72_u64));
        });
        assert_eq!(reservations, 2);
        let following = start_count_thread().expect("el anidado no reactivó el contador");
        assert_eq!(following.complete(), 0);
    }

    // The operation closes the interval that it found and opens another one.
    #[test]
    fn a_new_interval_inside_a_nested_count_does_not_change_it() {
        let guard = start_count_thread().expect("intervalo disponible");
        black_box(Box::new(73_u64));
        let (following, reservations) = count_reservations(|| {
            assert_eq!(guard.complete(), 1);
            start_count_thread().expect("intervalo disponible")
        });
        assert_eq!(reservations, 0);
        black_box(Box::new(75_u64));
        assert_eq!(following.complete(), 1);
    }

    #[test]
    fn finish_leaves_thread_available() {
        let guard = start_count_thread().expect("intervalo disponible");
        assert_eq!(guard.complete(), 0);
        assert!(start_count_thread().is_some());
    }
}
