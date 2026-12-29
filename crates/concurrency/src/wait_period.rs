//! Wait policy for a loop that sleeps at a single point: spin for a short while before sleeping,
//! only if there was recent activity, or sleep directly.
//!
//! Waking a thread asleep on an idle CPU costs as long as that CPU takes to leave its idle state
//! (in the virtual machine, about 110 µs). If the thread is still spinning when the notice arrives,
//! there is nothing to wake. Spinning uses CPU, so it is bounded twice: only with recent activity,
//! and only `rotation` since the loop ran out of work. When idle, it sleeps directly. Decision:
//! `docs/decisiones/0056-despertar-del-nucleo.md`.
//!
//! It is pure calculation over the times it receives: it does not read the clock, spin, or sleep.

#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

/// how much to spin and when there is recent activity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PolicyWait {
    /// how much it spins at most since the loop ran out of work. Zero never spins.
    pub rotation: Duration,
    /// how long the recent activity lasts after the last order or event handled.
    pub pane: Duration,
}

/// the state of the loop that the policy needs, with the times already taken.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StateWait {
    /// the current time.
    pub currently: Instant,
    /// since when the loop has had no work: the first idle turn of this streak.
    pub without_work_from: Instant,
    /// the last time the loop handled an event or sent an order to the voice.
    pub last_activity: Option<Instant>,
    /// there is speech in progress: it is being synthesized or audio remains to be written.
    pub speech_active: bool,
    /// the next real deadline of the loop: it is not waited beyond this.
    pub upper_bound: Instant,
}

/// what to do in this idle turn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WaitState {
    /// spin a short stretch and check the sources again; the spin ends at this time.
    Turn {
        /// time at which this streak's spin ends.
        until: Instant,
    },
    /// sleep until something wakes the loop or this time expires.
    Sleep {
        /// the deadline of the wait.
        until: Instant,
    },
}

impl PolicyWait {
    /// no spin: always sleep directly, like the loop of decision 0050.
    pub const WITHOUT_ROTATION: Self = Self {
        rotation: Duration::ZERO,
        pane: Duration::ZERO,
    };

    /// `true` if there is recent activity: speech in progress or an order within the window.
    #[must_use]
    pub fn there_is_activity(&self, current_status: &StateWait) -> bool {
        current_status.speech_active
            || current_status.last_activity.is_some_and(|hour| {
                current_status.currently.saturating_duration_since(hour) < self.pane
            })
    }

    /// Decides whether to spin or sleep. It spins only with recent activity, while this streak's
    /// spin is not exhausted, and if the spin ends before the deadline; otherwise it sleeps until
    /// the deadline.
    #[must_use]
    pub fn decide(&self, current_status: &StateWait) -> WaitState {
        let sleep_thread = WaitState::Sleep {
            until: current_status.upper_bound,
        };
        if self.rotation.is_zero() || !self.there_is_activity(current_status) {
            return sleep_thread;
        }
        let Some(until) = current_status.without_work_from.checked_add(self.rotation) else {
            return sleep_thread;
        };
        if current_status.currently < until && until <= current_status.upper_bound {
            WaitState::Turn { until }
        } else {
            sleep_thread
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    const ROTATION: Duration = Duration::from_micros(200);
    const WINDOW: Duration = Duration::from_millis(50);
    const POLICY: PolicyWait = PolicyWait {
        rotation: ROTATION,
        pane: WINDOW,
    };

    fn current_status(base: Instant, now_us: u64) -> StateWait {
        StateWait {
            currently: base + Duration::from_micros(now_us),
            without_work_from: base,
            last_activity: None,
            speech_active: false,
            upper_bound: base + Duration::from_millis(100),
        }
    }

    #[test]
    fn idle_state_sleeps_until_timeout() {
        let base = Instant::now();
        let idle = current_status(base, 0);
        assert_eq!(
            POLICY.decide(&idle),
            WaitState::Sleep {
                until: idle.upper_bound
            }
        );
    }

    #[test]
    fn active_speech_rotates_until_rotation_budget_expires() {
        let base = Instant::now();
        let mut speaking = current_status(base, 10);
        speaking.speech_active = true;
        assert_eq!(
            POLICY.decide(&speaking),
            WaitState::Turn {
                until: base + ROTATION
            }
        );
        speaking.currently = base + ROTATION;
        assert_eq!(
            POLICY.decide(&speaking),
            WaitState::Sleep {
                until: speaking.upper_bound
            }
        );
    }

    #[test]
    fn recent_command_rotates_but_old_command_does_not() {
        let order = Instant::now();
        let mut recent = current_status(order + Duration::from_millis(1), 0);
        recent.last_activity = Some(order);
        assert!(matches!(POLICY.decide(&recent), WaitState::Turn { .. }));
        let mut old_item = current_status(order + WINDOW, 0);
        old_item.last_activity = Some(order);
        assert!(matches!(POLICY.decide(&old_item), WaitState::Sleep { .. }));
    }

    #[test]
    fn rotation_disabled_never_rotates() {
        let base = Instant::now();
        let mut speaking = current_status(base, 0);
        speaking.speech_active = true;
        assert!(matches!(
            PolicyWait::WITHOUT_ROTATION.decide(&speaking),
            WaitState::Sleep { .. }
        ));
    }

    #[test]
    fn does_not_rotate_if_timeout_expires_first() {
        let base = Instant::now();
        let mut rushed = current_status(base, 0);
        rushed.speech_active = true;
        rushed.upper_bound = base + Duration::from_micros(100);
        assert_eq!(
            POLICY.decide(&rushed),
            WaitState::Sleep {
                until: rushed.upper_bound
            }
        );
    }
}
