//! How long the reader sleeps when it has nothing to do, and when its last sound has ended.

use std::time::{Duration, Instant};

use concurrency::{PolicyWait, StateWait, WaitState};

/// Maximum deadline to check the termination signals and the audio state.
const LIMIT_WAIT: Duration = Duration::from_millis(100);

/// Time for what the sound card already has. Wireless ones keep more.
const CARD_QUEUE: Duration = Duration::from_millis(200);

/// How long the end waits for the last phrase.
pub const LONGEST_END: Duration = Duration::from_secs(5);

/// The policy and the idle streak in progress.
#[derive(Debug)]
pub struct IdleWait {
    policy: PolicyWait,
    /// Since when the loop has found no work; `None` if the last pass had progress.
    without_work_from: Option<Instant>,
    /// The streak in progress has already spun at least one slice.
    streak_rotation: bool,
    /// Since when nothing is left to give to the sound card.
    quiet_from: Option<Instant>,
    /// Since when a run with a limit has had all its focuses.
    reached: Option<Instant>,
}

impl IdleWait {
    /// Starts without a streak.
    #[must_use]
    pub const fn new(policy: PolicyWait) -> Self {
        Self {
            policy,
            without_work_from: None,
            streak_rotation: false,
            quiet_from: None,
            reached: None,
        }
    }

    /// The pass had progress: the next wait starts a new streak.
    pub const fn on_progress(&mut self) {
        self.without_work_from = None;
        self.streak_rotation = false;
    }

    /// Tells whether the last sound has also left the card, which has its own queue.
    pub fn has_faded(&mut self, sounds: bool, now: Instant) -> bool {
        if sounds {
            self.quiet_from = None;
            return false;
        }
        let quiet_from = *self.quiet_from.get_or_insert(now);
        now.duration_since(quiet_from) >= CARD_QUEUE
    }

    /// The limit of the run was reached. Tells whether the end has waited too long since then.
    pub fn is_overdue(&mut self, now: Instant) -> bool {
        let reached = *self.reached.get_or_insert(now);
        now.duration_since(reached) > LONGEST_END
    }

    /// When the end stops waiting, if the limit of the run was reached.
    #[must_use]
    pub fn end(&self) -> Option<Instant> {
        self.reached.map(|reached| reached + LONGEST_END)
    }

    /// Decides what to do in this idle pass. It also returns whether this is the first spin pass of
    /// the streak, to count it.
    pub fn decide(
        &mut self,
        currently: Instant,
        last_activity: Instant,
        speech_active: bool,
        upper_bound: Instant,
    ) -> (WaitState, bool) {
        let from = *self.without_work_from.get_or_insert(currently);
        let wait_period = self.policy.decide(&StateWait {
            currently,
            without_work_from: from,
            last_activity: Some(last_activity),
            speech_active,
            upper_bound,
        });
        let new_streak = matches!(wait_period, WaitState::Turn { .. }) && !self.streak_rotation;
        self.streak_rotation |= new_streak;
        (wait_period, new_streak)
    }
}

/// The earliest real deadline, and never later than the periodic check.
pub fn next_wake(
    currently: Instant,
    deadlines: impl IntoIterator<Item = Option<Instant>>,
) -> Instant {
    deadlines
        .into_iter()
        .flatten()
        .fold(currently + LIMIT_WAIT, Instant::min)
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // A pending window is the moment to wake, neither before nor after.
    #[test]
    fn a_pending_window_sets_the_next_wake() {
        let start = Instant::now();
        let window = start + Duration::from_millis(50);
        assert_eq!(next_wake(start, [None, Some(window)]), window);
        assert_eq!(next_wake(window, [Some(window)]), window);
        assert_eq!(next_wake(window, [None]), window + LIMIT_WAIT);
    }

    // The end waits for the queue of the card since the last sound, and not for ever.
    #[test]
    fn the_end_waits_for_the_last_sound() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut wait = IdleWait::new(PolicyWait::WITHOUT_ROTATION);
        assert!(!wait.has_faded(false, start));
        assert!(!wait.has_faded(true, after(100)));
        assert!(!wait.has_faded(false, after(150)));
        assert!(!wait.has_faded(false, after(300)) && wait.has_faded(false, after(350)));
        assert_eq!(wait.end(), None);
        assert!(!wait.is_overdue(start) && !wait.is_overdue(start + LONGEST_END));
        assert_eq!(wait.end(), Some(start + LONGEST_END));
        assert!(wait.is_overdue(start + LONGEST_END * 2));
    }
}
