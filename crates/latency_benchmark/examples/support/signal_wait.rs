//! The wait of the sleeping thread, and how each signal was noticed.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// Cap for each `park_timeout` of the sleeping thread: it only prevents hanging if something goes
/// wrong.
const LIMIT_PARK: Duration = Duration::from_secs(2);

/// What the two threads share.
pub(crate) struct Quote {
    pub(crate) base: Instant,
    /// Time (ns since `base`) at which the waker did `unpark`.
    pub(crate) output_ns: AtomicU64,
    /// The sleeping thread is about to enter its wait.
    pub(crate) armed: AtomicBool,
    /// The waker has already taken its time and called `unpark`.
    pub(crate) event_signal: AtomicBool,
}

impl Quote {
    pub(crate) fn now_ns(&self) -> u64 {
        u64::try_from(self.base.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }
}

/// What the sleeping thread measures.
pub(crate) struct Measurement {
    pub(crate) wakeups: Vec<u64>,
    pub(crate) in_rotation: usize,
    /// Delays of the ones that found the signal before the first wait, which nobody woke.
    pub(crate) without_wait: Vec<u64>,
    pub(crate) cpu: Duration,
    pub(crate) wall: Duration,
}

/// How the signal was noticed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    Spinning,
    Waiting,
    /// It was already there when the thread was going to wait.
    BeforeWaiting,
}

impl Measurement {
    /// Notes a delay with the ones of its way. Spinning is a part of what the reader does to wake up.
    pub(crate) fn note(&mut self, way: Way, delay: u64) {
        self.in_rotation += usize::from(way == Way::Spinning);
        if way == Way::BeforeWaiting {
            self.without_wait.push(delay);
        } else {
            self.wakeups.push(delay);
        }
    }
}

/// Waits for the signal, first spinning if it was requested.
pub(crate) fn wait_signal(quotation: &Quote, rotation: Duration) -> Way {
    wait_signal_with(quotation, rotation, || thread::park_timeout(LIMIT_PARK))
}

/// The same with another way of sleeping.
fn wait_signal_with(quotation: &Quote, rotation: Duration, mut sleep: impl FnMut()) -> Way {
    if rotate(quotation, rotation) {
        return Way::Spinning;
    }
    let mut way = Way::BeforeWaiting;
    while !quotation.event_signal.load(Ordering::Acquire) {
        way = Way::Waiting;
        sleep();
    }
    way
}

/// Spins until `rotation`, watching the signal; `true` if the signal arrived while spinning.
fn rotate(quotation: &Quote, rotation: Duration) -> bool {
    if rotation.is_zero() {
        return false;
    }
    let startup_state = Instant::now();
    while startup_state.elapsed() < rotation {
        if quotation.event_signal.load(Ordering::Acquire) {
            return true;
        }
        for _ in 0..32 {
            std::hint::spin_loop();
        }
    }
    false
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // A signal that is there before the wait is of nobody who slept.
    #[test]
    fn a_signal_before_the_wait_is_counted_apart() {
        let quotation = Quote {
            base: Instant::now(),
            output_ns: AtomicU64::new(0),
            armed: AtomicBool::new(false),
            event_signal: AtomicBool::new(true),
        };
        let mut metric = Measurement {
            wakeups: Vec::new(),
            in_rotation: 0,
            without_wait: Vec::new(),
            cpu: Duration::ZERO,
            wall: Duration::ZERO,
        };
        metric.note(wait_signal(&quotation, Duration::ZERO), 7);
        metric.note(wait_signal(&quotation, Duration::from_secs(5)), 8);
        quotation.event_signal.store(false, Ordering::Release);
        // the signal comes while the thread sleeps for the second time
        let mut sleeps = 0;
        let way = wait_signal_with(&quotation, Duration::ZERO, || {
            sleeps += 1;
            quotation.event_signal.store(sleeps == 2, Ordering::Release);
        });
        assert_eq!((way, sleeps), (Way::Waiting, 2));
        metric.note(way, 9);
        assert_eq!((metric.without_wait, metric.wakeups), (vec![7], vec![8, 9]));
        assert_eq!(metric.in_rotation, 1);
    }
}
