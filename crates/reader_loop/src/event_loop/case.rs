//! the f08.050 test pause: the loop puts the core to sleep on purpose once, after the first phrase,
//! and reports it on the error output so a script can send the key during the pause and check that
//! the cut does not depend on the core.

use std::io::Write as _;
use std::time::{Duration, Instant};

use messages::speak_focus::TYPE_PAUSE_CORE;

use super::ReaderLoop;

impl ReaderLoop {
    /// puts the core to sleep once if the test option requested it; the pause is consumed when
    /// taken.
    pub(super) fn pause_of_test(&mut self) {
        let Some(wait_period) = self.pause_pending.take() else {
            return;
        };
        // the times are of the clock of the marks, to tell which key came in between
        let milliseconds = wait_period.as_millis();
        let start = self.desk.marker.now_ns();
        let mut errors = std::io::stderr();
        let _ = writeln!(
            errors,
            "{TYPE_PAUSE_CORE}: ms={milliseconds} desde_ns={start}"
        );
        sleep_unless(wait_period, || self.desk.host.is_end_asked());
        let end = self.desk.marker.now_ns();
        let _ = writeln!(errors, "{TYPE_PAUSE_CORE}_fin: hasta_ns={end}");
    }
}

// Sleep for a time, or until somebody asks for the end.
fn sleep_unless(time: Duration, is_end_asked: impl Fn() -> bool) {
    const LOOK: Duration = Duration::from_millis(20);
    let start = Instant::now();
    while !is_end_asked() {
        let left = time.saturating_sub(start.elapsed());
        if left.is_zero() {
            break;
        }
        std::thread::sleep(left.min(LOOK));
    }
}

#[cfg(test)]
mod test_suite {
    use std::cell::Cell;

    use super::*;

    // The signal to close ends a pause of an hour, and nothing else shortens it.
    #[test]
    fn the_end_wakes_up_a_long_pause() {
        let looks = Cell::new(0);
        let start = Instant::now();
        sleep_unless(Duration::from_hours(1), || {
            looks.replace(looks.get() + 1) == 2
        });
        assert_eq!(looks.get(), 3);
        assert!(start.elapsed() < Duration::from_mins(1));
        let pause = Duration::from_millis(45);
        let start = Instant::now();
        sleep_unless(pause, || false);
        assert!(start.elapsed() >= pause);
    }
}
