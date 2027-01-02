//! How long the name of a focus is waited for, while its answers go on coming.

use std::time::{Duration, Instant};

/// Time that each answer gives for the next one, and the longest of a whole name.
const STEP: Duration = Duration::from_millis(150);
const LONGEST: Duration = Duration::from_millis(800);

#[derive(Clone, Copy)]
pub(super) struct Patience {
    deadline: Instant,
    limit: Instant,
}

impl Patience {
    // Begin to wait.
    pub(super) fn start(now: Instant) -> Self {
        Self {
            deadline: now + STEP,
            limit: now + LONGEST,
        }
    }

    // An answer came, so the next one may take as long.
    pub(super) fn renew(&mut self, now: Instant) {
        self.deadline = self.limit.min(now + STEP);
    }

    // When to stop waiting.
    pub(super) const fn deadline(&self) -> Instant {
        self.deadline
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // A label that is confirmed after 55 ms still has time for its name, and nobody waits for ever.
    #[test]
    fn each_answer_gives_time_for_the_next_one() {
        let start = Instant::now();
        let mut patience = Patience::start(start);
        let confirmed = start + Duration::from_millis(55);
        assert!(patience.deadline() > confirmed);
        patience.renew(confirmed);
        assert!(patience.deadline() > confirmed + Duration::from_millis(50));
        for step in 1..20 {
            patience.renew(start + Duration::from_millis(100 * step));
        }
        assert_eq!(patience.deadline(), start + LONGEST);
    }
}
