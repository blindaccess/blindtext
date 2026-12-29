//! When the loop is so late that it is worth giving up low-priority announcements.
//!
//! The lag is measured from when the bus loop received the event until the core processes it. Past
//! the threshold, the focus is still said (high priority) but its second time is omitted, so as not
//! to delay the next focus. Deciding this neither reserves nor queries anything.

use std::time::Duration;

/// Lag from which it is considered overload: about two and a half cycles of the VM's audio graph
/// (21.3 ms each). Later than that the focus already arrives late and adding text would delay the
/// next one.
pub const THRESHOLD: Duration = Duration::from_millis(50);

/// `true` if the loop's lag exceeds the threshold.
#[must_use]
pub fn is_overload(observed_lag: Duration) -> bool {
    observed_lag > THRESHOLD
}

/// `true` if the second time of a focus is omitted: there is overload and the first time has
/// already said something. If the first time was empty (the mirror did not know the object), the
/// second time is the only announcement of the focus: omitting it would leave it silent, and the
/// last focus is always said (f11.030).
#[must_use]
pub fn omit_second_time(overload: bool, first_said_something: bool) -> bool {
    overload && first_said_something
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn normal_delay_is_not_overload() {
        assert!(!is_overload(Duration::ZERO));
        assert!(!is_overload(Duration::from_micros(800)));
        assert!(!is_overload(THRESHOLD));
    }

    #[test]
    fn overload_occurs_above_threshold() {
        assert!(is_overload(THRESHOLD + Duration::from_nanos(1)));
        assert!(is_overload(Duration::from_millis(200)));
    }

    #[test]
    fn under_load_skips_second_announcement_if_first_said_something() {
        assert!(omit_second_time(true, true));
    }

    #[test]
    fn never_skip_second_tone_if_it_would_leave_focus_silent() {
        assert!(!omit_second_time(true, false));
    }

    #[test]
    fn second_timing_is_reported_without_overload() {
        assert!(!omit_second_time(false, true));
        assert!(!omit_second_time(false, false));
    }
}
