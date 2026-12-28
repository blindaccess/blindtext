//! The decision of what is said for each focus and when: the last focus wins.
//!
//! Each focus change has a generation number (the cause). The first time is said as soon as the
//! focus arrives, so the mirror already knows. The second time waits for the request batch; if
//! another focus arrives meanwhile, the previous one's second time is discarded. It does not
//! reserve memory nor talk to anyone: it only keeps count.

/// What a new focus left.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Handoff {
    /// There was a pending second time and it is discarded.
    pub there_was_pending: bool,
}

/// The two-time state machine.
#[derive(Debug, Default)]
pub struct TwoTimes {
    /// The cause of the focus in charge.
    current_state: u32,
    /// The cause of the pending batch, if there is one.
    pending: Option<u32>,
}

impl TwoTimes {
    /// No focus yet.
    #[must_use]
    pub const fn new_item() -> Self {
        Self {
            current_state: 0,
            pending: None,
        }
    }

    /// Starts a focus: it takes charge and discards what the previous one was waiting for.
    pub fn on_focus(&mut self, cause: u32) -> Handoff {
        let there_was_pending = self.pending.take().is_some();
        self.current_state = cause;
        Handoff { there_was_pending }
    }

    /// The cause that identifies the current focus.
    pub(super) const fn current_cause(&self) -> u32 {
        self.current_state
    }

    /// The batch of `causa` is in progress and awaits its second time.
    pub fn batch_started(&mut self, cause: u32) {
        if cause == self.current_state {
            self.pending = Some(cause);
        }
    }

    /// The batch of `causa` ended: `true` if its second time should be said.
    pub fn second_time(&mut self, cause: u32) -> bool {
        if self.pending == Some(cause) {
            self.pending = None;
        }
        cause == self.current_state
    }

    /// The batch was abandoned without saying its second time.
    pub fn batch_discarded(&mut self) {
        self.pending = None;
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn first_focus_discards_nothing_and_uses_its_second_timestamp() {
        let mut two = TwoTimes::new_item();
        assert_eq!(two.on_focus(1), Handoff::default());
        two.batch_started(1);
        assert!(two.second_time(1));
    }

    #[test]
    fn new_focus_discards_previous_focus_second_timing() {
        let mut two = TwoTimes::new_item();
        two.on_focus(1);
        two.batch_started(1);
        let handoff = two.on_focus(2);
        assert!(handoff.there_was_pending);
        assert!(!two.second_time(1));
        assert!(two.second_time(2));
    }

    #[test]
    fn second_timing_not_for_current_focus_is_discarded() {
        let mut two = TwoTimes::new_item();
        two.on_focus(1);
        two.batch_started(1);
        two.on_focus(2);
        two.batch_started(2);
        assert!(!two.second_time(1));
        assert!(two.second_time(2));
    }

    #[test]
    fn only_last_focus_in_burst_gets_second_announcement() {
        let mut two = TwoTimes::new_item();
        let mut discarded_items = 0;
        for cause in 1..=30 {
            if two.on_focus(cause).there_was_pending {
                discarded_items += 1;
            }
            two.batch_started(cause);
        }
        // Each new focus discarded the previous one's second time.
        assert_eq!(discarded_items, 29);
        for cause in 1..30 {
            assert!(!two.second_time(cause));
        }
        assert!(two.second_time(30));
    }

    #[test]
    fn old_focus_batch_is_not_recorded() {
        let mut two = TwoTimes::new_item();
        two.on_focus(5);
        two.batch_started(4);
        assert_eq!(two.pending, None);
        two.batch_started(5);
        two.batch_started(4);
        assert_eq!(two.pending, Some(5));
        assert!(!two.second_time(4));
        assert!(two.second_time(5));
    }
}
