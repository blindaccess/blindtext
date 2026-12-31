//! the f08.050 test pause: the loop puts the core to sleep on purpose once, after the first phrase,
//! and reports it on the error output so a script can send the key during the pause and check that
//! the cut does not depend on the core.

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
        eprintln!("{TYPE_PAUSE_CORE}: ms={milliseconds} desde_ns={start}");
        std::thread::sleep(wait_period);
        let end = self.desk.marker.now_ns();
        eprintln!("{TYPE_PAUSE_CORE}_fin: hasta_ns={end}");
    }
}
