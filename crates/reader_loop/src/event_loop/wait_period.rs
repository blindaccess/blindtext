//! The loop's wait (f11.029): it sleeps at a single point, and with spin configured it spins for a
//! short while first, only if there was recent activity. The decision belongs to
//! `concurrency::PolicyWait`; here the idle streak is tracked, a spin slice is run, and it
//! sleeps until the next real deadline.

use std::time::{Duration, Instant};

use application_layer::{queries::AskedSelection, waiting_speech::Occupancy};
use concurrency::{PolicyWait, StateWait, WaitState};

use super::{ReaderLoop, TIMEOUT_SHUTDOWN};

/// Maximum deadline to check the termination signals and the audio state.
const LIMIT_WAIT: Duration = Duration::from_millis(100);

/// Time for what the sound card already has. Wireless ones keep more.
const CARD_QUEUE: Duration = Duration::from_millis(200);

/// Processor pauses of each spin slice, between one look at the sources and the next. Each
/// `spin_loop` is a `pause` instruction, about 40 ns on a current processor: the slice lasts one or
/// two microseconds.
const PAUSES_PER_SEGMENT: u32 = 32;

/// The policy and the idle streak in progress.
pub struct WaitLoop {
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

impl WaitLoop {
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

    // Tell whether the last sound has also left the card, which has its own queue.
    fn has_faded(&mut self, sounds: bool) -> bool {
        if sounds {
            self.quiet_from = None;
            return false;
        }
        self.quiet_from.get_or_insert_with(Instant::now).elapsed() >= CARD_QUEUE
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

impl ReaderLoop {
    /// Sleeps until something wakes the loop or the next real deadline expires. There is no short
    /// wait for "there is voice in progress": the voice and the audio signal by themselves. With
    /// spin configured and recent activity, it spins a slice and returns, until the streak's spin
    /// is used up.
    pub(super) fn sleep_thread(&mut self, upper_bound: Option<u32>) {
        let currently = Instant::now();
        let terminal = self.announcement.terminal.deadline();
        let deadlines = [
            self.timeout_shutdown(upper_bound),
            self.timeout_window(),
            self.announcement.relations.deadline(),
            self.announcement.live_regions.deadline(currently),
            self.announcement.selection.questions.deadline(),
            self.announcement.selection_change.deadline(),
            self.commands.selection.deadline(),
            self.value_copy.selection.deadline(),
            self.commands.lock_keys.deadline(),
            self.announcement.hyperlink.deadline(),
            terminal
                .filter(|deadline| *deadline > currently || self.voice.accepts_terminal_output()),
        ];
        let until = next_wake(currently, deadlines);
        let (wait_period, new_streak) = self.wait_period.decide(
            currently,
            self.awaited.last_order(),
            self.voice.active(),
            until,
        );
        match wait_period {
            WaitState::Turn { .. } => {
                self.counters.streaks_with_rotation += u32::from(new_streak);
                self.counters.segments_of_rotation += 1;
                turn_a_segment();
            }
            WaitState::Sleep { until } => self.live.wait_until_ready(until),
        }
    }

    /// When the wait for the last phrase expires, if the requested number of focus announcements
    /// has already been said.
    pub(super) fn timeout_shutdown(&self, upper_bound: Option<u32>) -> Option<Instant> {
        upper_bound
            .filter(|upper_bound| self.counters.attended_focuses() >= *upper_bound)
            .and(self.wait_period.reached)
            .map(|reached| reached + TIMEOUT_SHUTDOWN)
    }

    // The reader that was asked to close waits for its last phrase, but not for ever.
    pub(super) fn output_finished(&mut self, stream_available: bool) -> bool {
        self.commands.exit_request.is_some_and(|since| {
            !stream_available
                || since.elapsed() > TIMEOUT_SHUTDOWN
                || self.announcement.unsaid.occupancy() == Occupancy::Empty
                    && self.wait_period.has_faded(self.voice.sounds())
        })
    }

    /// The requested number of focus announcements has been said and the last phrase has ended, or
    /// the closing deadline has passed.
    pub(super) fn fulfilled(&mut self, upper_bound: Option<u32>) -> bool {
        let Some(upper_bound) = upper_bound else {
            return false;
        };
        if self.counters.attended_focuses() < upper_bound {
            return false;
        }
        // what is still to be said does not hold the end for ever
        let reached = *self.wait_period.reached.get_or_insert_with(Instant::now);
        reached.elapsed() > TIMEOUT_SHUTDOWN
            || self.retry.pending().is_none()
                && self.details.pending.is_none()
                && self.wait_period.has_faded(self.voice.sounds())
    }
}

// The earliest real deadline, and never later than the periodic check.
fn next_wake(currently: Instant, deadlines: impl IntoIterator<Item = Option<Instant>>) -> Instant {
    deadlines
        .into_iter()
        .flatten()
        .fold(currently + LIMIT_WAIT, Instant::min)
}

/// Spins a short slice without yielding the CPU and returns, so the loop looks at its sources
/// again.
fn turn_a_segment() {
    for _ in 0..PAUSES_PER_SEGMENT {
        std::hint::spin_loop();
    }
}

#[cfg(test)]
mod test_suite {
    use super::{Duration, Instant, LIMIT_WAIT, next_wake};

    // A pending window is the moment to wake, neither before nor after.
    #[test]
    fn a_pending_window_sets_the_next_wake() {
        let start = Instant::now();
        let window = start + Duration::from_millis(50);
        assert_eq!(next_wake(start, [None, Some(window)]), window);
        assert_eq!(next_wake(window, [Some(window)]), window);
        assert_eq!(next_wake(window, [None]), window + LIMIT_WAIT);
    }
}
