//! The loop's wait (f11.029): it sleeps at a single point, and with spin configured it spins for a
//! short while first, only if there was recent activity.

use std::time::{Duration, Instant};

use application_layer::{
    idle_wait::{LONGEST_END, next_wake},
    queries::AskedSelection,
    waiting_speech::Occupancy,
};
use concurrency::WaitState;

use super::ReaderLoop;

/// Processor pauses of each spin slice, between one look at the sources and the next. Each
/// `spin_loop` is a `pause` instruction, about 40 ns on a current processor: the slice lasts one or
/// two microseconds.
const PAUSES_PER_SEGMENT: u32 = 32;

impl ReaderLoop {
    /// Sleeps until something wakes the loop or the next real deadline expires. There is no short
    /// wait for "there is voice in progress": the voice and the audio signal by themselves. With
    /// spin configured and recent activity, it spins a slice and returns, until the streak's spin
    /// is used up.
    pub(super) fn sleep_thread(&mut self, upper_bound: Option<u32>) {
        let currently = Instant::now();
        let terminal = self.announcement.terminal.deadline();
        let now = self.desk.marker.now_ns();
        let doubt = self.writing.edits.doubt_ends(now);
        let doubt = doubt.map(|end| currently + Duration::from_nanos(end.saturating_sub(now)));
        let deadlines = [
            self.timeout_shutdown(upper_bound),
            self.timeout_window(),
            self.announcement.relations.deadline(),
            self.announcement.live_regions.deadline(currently),
            self.announcement.selection.questions.deadline(),
            self.announcement.selection_change.deadline(),
            self.announcement.notifications.deadline(),
            self.commands.selection.deadline(),
            self.value_copy.selection.deadline(),
            self.commands.lock_keys.deadline(),
            self.announcement.hyperlink.deadline(),
            doubt,
            terminal
                .filter(|deadline| *deadline > currently || self.voice.accepts_terminal_output()),
        ];
        let until = next_wake(currently, deadlines);
        let (wait_period, new_streak) = self.idle_wait.decide(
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
            WaitState::Sleep { until } => self.desk.live.wait_until_ready(until),
        }
    }

    /// When the wait for the last phrase expires, if the requested number of focus announcements
    /// has already been said.
    pub(super) fn timeout_shutdown(&self, upper_bound: Option<u32>) -> Option<Instant> {
        upper_bound
            .filter(|upper_bound| self.counters.attended_focuses() >= *upper_bound)
            .and(self.idle_wait.end())
    }

    // The reader that was asked to close waits for its last phrase, but not for ever.
    pub(super) fn output_finished(&mut self, stream_available: bool) -> bool {
        self.commands.exit_request.is_some_and(|since| {
            !stream_available
                || since.elapsed() > LONGEST_END
                || self.announcement.unsaid.occupancy() == Occupancy::Empty
                    && self
                        .idle_wait
                        .has_faded(self.voice.sounds(), Instant::now())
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
        let now = Instant::now();
        self.idle_wait.is_overdue(now)
            || self.retry.pending().is_none()
                && self.details.pending.is_none()
                && self.idle_wait.has_faded(self.voice.sounds(), now)
    }
}

/// Spins a short slice without yielding the CPU and returns, so the loop looks at its sources
/// again.
fn turn_a_segment() {
    for _ in 0..PAUSES_PER_SEGMENT {
        std::hint::spin_loop();
    }
}
