//! Whether the thread that speaks still goes on.

use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Longest silence of a thread that has work. A slow processor needs a few seconds for a phrase.
const LONGEST_SILENCE: Duration = Duration::from_secs(30);
/// Time that the end of the reader gives to a thread that may be stuck.
const LONGEST_END: Duration = Duration::from_secs(3);
/// Sleep between two looks at a thread that ends.
const NAP: Duration = Duration::from_millis(5);

/// The last sign of the thread while it had work.
pub(super) struct WorkerProgress {
    processed: u64,
    since: Instant,
}

impl WorkerProgress {
    pub(super) fn new() -> Self {
        Self {
            processed: 0,
            since: Instant::now(),
        }
    }

    /// The thread had nothing to do until now.
    pub(super) fn start(&mut self, now: Instant) {
        self.since = now;
    }

    /// Note what arrived, and tell whether the thread has been silent for too long.
    pub(super) fn is_stuck(&mut self, processed: u64, samples: usize, now: Instant) -> bool {
        if samples > 0 || processed != self.processed {
            self.processed = processed;
            self.since = now;
        }
        now.saturating_duration_since(self.since) > LONGEST_SILENCE
    }
}

/// Wait for a thread, unless a call to the device never returns.
pub(super) fn join_in_time(lever: JoinHandle<()>) {
    join_before(lever, Instant::now, || std::thread::sleep(NAP));
}

// The same wait with the clock and the sleep given.
fn join_before(lever: JoinHandle<()>, mut now: impl FnMut() -> Instant, mut nap: impl FnMut()) {
    let limit = now() + LONGEST_END;
    while !lever.is_finished() && now() < limit {
        nap();
    }
    if lever.is_finished() {
        let _ = lever.join();
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn only_a_long_silence_with_work_is_a_stop() {
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let mut progress = WorkerProgress::new();
        progress.start(start);
        assert!(!progress.is_stuck(0, 0, after(29)));
        assert!(!progress.is_stuck(0, 512, after(29)));
        assert!(!progress.is_stuck(1, 0, after(58)));
        assert!(!progress.is_stuck(1, 0, after(88)));
        assert!(progress.is_stuck(1, 0, after(89)));
        progress.start(after(200));
        assert!(!progress.is_stuck(1, 0, after(201)));
    }

    // The wait is in another thread, so one that never ends does not hold the tests.
    #[test]
    fn the_end_waits_no_more_than_its_limit() {
        let (hold, wait) = std::sync::mpsc::channel::<()>();
        let (ended, end) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let start = Instant::now();
            let clock = std::cell::Cell::new(start);
            let stuck = std::thread::spawn(move || {
                let _ = wait.recv();
            });
            let nap = || {
                clock.set(clock.get() + NAP);
                assert!(clock.get() - start <= LONGEST_END + NAP, "waits too long");
            };
            join_before(stuck, || clock.get(), nap);
            let _ = ended.send(clock.get() - start);
        });
        let waited = end.recv_timeout(LONGEST_END * 5);
        drop(hold);
        assert!(waited.is_ok_and(|waited| waited >= LONGEST_END));
    }

    #[test]
    fn a_stuck_thread_does_not_hold_the_end() {
        let (hold, wait) = std::sync::mpsc::channel::<()>();
        let (ended, end) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            join_in_time(std::thread::spawn(move || {
                let _ = wait.recv();
            }));
            let _ = ended.send(());
        });
        let returned = end.recv_timeout(LONGEST_END * 5);
        drop(hold);
        assert!(returned.is_ok());
    }
}
