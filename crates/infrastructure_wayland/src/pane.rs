//! Fixed time window to group grab changes.

use std::time::{Duration, Instant};
use thiserror::Error;

pub(crate) const DURATION_WINDOW: Duration = Duration::from_millis(10);

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct WindowShortcuts {
    upper_bound: Option<Instant>,
}

#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub(crate) enum ErrorWindowShortcuts {
    #[error("atajos.plazo_invalido")]
    TimeoutInvalid,
}

impl WindowShortcuts {
    /// Starts a ten-millisecond window only if none is scheduled yet.
    ///
    /// # Errors
    /// Fails if the limit instant cannot be represented.
    pub(crate) fn schedule(&mut self, currently: Instant) -> Result<(), ErrorWindowShortcuts> {
        if self.upper_bound.is_some() {
            return Ok(());
        }
        self.upper_bound = Some(
            currently
                .checked_add(DURATION_WINDOW)
                .ok_or(ErrorWindowShortcuts::TimeoutInvalid)?,
        );
        Ok(())
    }

    #[must_use]
    pub(crate) fn expired_deadline(&self, currently: Instant) -> bool {
        self.upper_bound
            .is_some_and(|upper_bound| currently >= upper_bound)
    }

    #[must_use]
    pub(crate) const fn upper_bound(&self) -> Option<Instant> {
        self.upper_bound
    }

    pub(crate) fn confirm_sending(&mut self) {
        self.upper_bound = None;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    fn add_values(instant: Instant, duration: Duration) -> Instant {
        instant.checked_add(duration).unwrap()
    }

    #[test]
    fn does_not_expire_before_scheduling_and_honors_inclusive_limit() {
        let startup_state = Instant::now();
        let mut pane = WindowShortcuts::default();

        assert_eq!(pane.upper_bound(), None);
        assert!(!pane.expired_deadline(startup_state));
        pane.schedule(startup_state).unwrap();
        assert_eq!(
            pane.upper_bound(),
            Some(add_values(startup_state, DURATION_WINDOW))
        );
        assert!(!pane.expired_deadline(add_values(startup_state, Duration::from_millis(9))));
        assert!(pane.expired_deadline(add_values(startup_state, Duration::from_millis(10))));
    }

    #[test]
    fn rearming_does_not_extend_pending_window() {
        let startup_state = Instant::now();
        let new_application = add_values(startup_state, Duration::from_millis(9));
        let limit_original = add_values(startup_state, DURATION_WINDOW);
        let mut pane = WindowShortcuts::default();

        pane.schedule(startup_state).unwrap();
        pane.schedule(new_application).unwrap();

        assert_eq!(pane.upper_bound(), Some(limit_original));
        assert!(pane.expired_deadline(limit_original));
    }

    #[test]
    fn confirming_send_clears_state_and_allows_new_window() {
        let startup_state = Instant::now();
        let reboot_cycle = add_values(startup_state, Duration::from_millis(20));
        let mut pane = WindowShortcuts::default();

        pane.schedule(startup_state).unwrap();
        pane.confirm_sending();
        assert_eq!(pane.upper_bound(), None);
        assert!(!pane.expired_deadline(reboot_cycle));

        pane.schedule(reboot_cycle).unwrap();
        assert_eq!(
            pane.upper_bound(),
            Some(add_values(reboot_cycle, DURATION_WINDOW))
        );
    }
}
