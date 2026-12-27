//! Ask again for the subscriptions that a slow registry did not confirm.

use std::time::{Duration, Instant};

const WAIT_INITIAL: Duration = Duration::from_secs(5);
const WAIT_MAXIMUM: Duration = Duration::from_secs(60);

/// The first event without confirmation and when to ask for it again.
#[derive(Default)]
pub(super) struct RegistrationRetry {
    next_event: usize,
    due: Option<Instant>,
    failures: u32,
}

impl RegistrationRetry {
    // Remember how far the registry confirmed the list.
    pub(super) const fn note_progress(&mut self, next_event: usize) {
        self.next_event = next_event;
    }

    // Double the wait after each failure, up to a minute.
    pub(super) fn defer(&mut self, now: Instant) {
        let factor = 1_u32.checked_shl(self.failures).unwrap_or(u32::MAX);
        let wait = WAIT_INITIAL.saturating_mul(factor).min(WAIT_MAXIMUM);
        self.failures = self.failures.saturating_add(1);
        self.due = now.checked_add(wait);
    }

    pub(super) const fn due(&self) -> Option<Instant> {
        self.due
    }

    pub(super) fn is_due(&self, now: Instant) -> bool {
        self.due.is_some_and(|due| due <= now)
    }

    // Take the event that continues the list once its time comes.
    pub(super) fn take_due(&mut self, now: Instant) -> Option<usize> {
        self.is_due(now).then(|| {
            self.due = None;
            self.next_event
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{RegistrationRetry, WAIT_INITIAL, WAIT_MAXIMUM};
    use std::time::Instant;

    #[test]
    fn retry_continues_from_the_unconfirmed_event() {
        let now = Instant::now();
        let mut retry = RegistrationRetry::default();
        assert_eq!(retry.take_due(now + WAIT_MAXIMUM), None);
        retry.note_progress(3);
        retry.defer(now);
        assert_eq!(retry.take_due(now), None);
        assert_eq!(retry.take_due(now + WAIT_INITIAL), Some(3));
        assert_eq!(retry.take_due(now + WAIT_MAXIMUM), None);
    }

    #[test]
    fn wait_doubles_up_to_the_maximum() {
        let now = Instant::now();
        let mut retry = RegistrationRetry::default();
        for expected in [5, 10, 20, 40, 60, 60] {
            retry.defer(now);
            let wait = retry.due().map(|due| (due - now).as_secs());
            assert_eq!(wait, Some(expected));
        }
    }
}
