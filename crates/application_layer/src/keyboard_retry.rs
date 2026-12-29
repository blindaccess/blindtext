//! When to ask again for a keyboard that the reader does not have.

use std::time::{Duration, Instant};

/// The bus notice is the main path; this covers a notice that never came, so it is spaced.
const RETRY: Duration = Duration::from_secs(30);

/// The first wait after a loss, doubled after each failure until it reaches `RETRY`.
const FIRST_RETRY: Duration = Duration::from_secs(1);

/// The wait for the next attempt, and whether the loss still has to be told.
pub struct KeyboardRetry {
    last_attempt: Instant,
    wait: Duration,
    untold: bool,
}

impl KeyboardRetry {
    /// Nothing was lost: only the spaced attempts remain.
    #[must_use]
    pub const fn new(now: Instant) -> Self {
        Self {
            last_attempt: now,
            wait: RETRY,
            untold: false,
        }
    }

    /// The input service ended by itself: try soon and remember to tell it.
    #[must_use]
    pub const fn after_loss(now: Instant) -> Self {
        Self {
            last_attempt: now,
            wait: FIRST_RETRY,
            untold: true,
        }
    }

    #[must_use]
    pub fn due(&self, now: Instant) -> bool {
        now.duration_since(self.last_attempt) >= self.wait
    }

    /// Count an attempt that is about to start, and wait longer after it.
    pub fn attempt(&mut self, now: Instant) {
        self.last_attempt = now;
        self.wait = self.wait.saturating_mul(2).min(RETRY);
    }

    /// Give the pending notice of the loss, once.
    pub fn take_untold(&mut self) -> bool {
        std::mem::take(&mut self.untold)
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn a_loss_is_retried_soon_and_then_less_often() {
        let mut now = Instant::now();
        let mut retry = KeyboardRetry::after_loss(now);
        assert!(!retry.due(now));
        for seconds in [1, 2, 4, 8, 16, 30, 30] {
            assert!(!retry.due(now + Duration::from_millis(seconds * 1_000 - 1)));
            now += Duration::from_secs(seconds);
            assert!(retry.due(now));
            retry.attempt(now);
        }
    }

    #[test]
    fn a_loss_is_told_once_and_a_normal_start_tells_nothing() {
        let now = Instant::now();
        let mut lost = KeyboardRetry::after_loss(now);
        assert!(lost.take_untold());
        assert!(!lost.take_untold());
        assert!(!KeyboardRetry::new(now).take_untold());
        assert!(!KeyboardRetry::new(now).due(now + Duration::from_secs(29)));
    }
}
