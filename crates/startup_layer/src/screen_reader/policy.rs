//! The scheduling policy the system gave to the audio callback thread.
//!
//! The callback publishes it to the flow control when it runs for the first time. As the flow
//! starts at mount and the first callback takes a few milliseconds, a short deadline is waited
//! before deciding whether to warn. Without real time the audio cycle target is not sustained, and
//! that is announced by voice on starting.

use std::time::{Duration, Instant};

use infrastructure_audio::{ControlAudio, Scheduling};
use messages::speak_focus::{
    POLICY_BATCHES, POLICY_FIFO, POLICY_INACTIVE, POLICY_PER_TURNS, POLICY_SHARED, POLICY_UNKNOWN,
};

pub use infrastructure_audio::PolicyCallback;

/// How long is waited at most for the callback to publish its policy.
const TIMEOUT_POLICY: Duration = Duration::from_millis(250);
/// Pause between reads while the policy has not arrived.
const PAUSE_POLICY: Duration = Duration::from_millis(2);

/// Waits up to the deadline for the flow's first callback to publish its thread's policy.
#[must_use]
pub fn wait_policy(control: &ControlAudio) -> Option<PolicyCallback> {
    let upper_bound = Instant::now() + TIMEOUT_POLICY;
    loop {
        if let Some(policy) = control.policy_thread() {
            return Some(policy);
        }
        if Instant::now() >= upper_bound {
            return None;
        }
        std::thread::sleep(PAUSE_POLICY);
    }
}

/// The name under which the policy is reported: the kernel's `SCHED_*` code, in lowercase.
#[must_use]
pub fn name_policy(scheduling: Scheduling) -> &'static str {
    match scheduling {
        Scheduling::Fifo => POLICY_FIFO,
        Scheduling::PerTurns => POLICY_PER_TURNS,
        Scheduling::SharedResource => POLICY_SHARED,
        Scheduling::Batches => POLICY_BATCHES,
        Scheduling::Inactive => POLICY_INACTIVE,
        Scheduling::Unrecognized => POLICY_UNKNOWN,
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn policies_have_unique_names() {
        let mut names: Vec<&str> = [
            Scheduling::Fifo,
            Scheduling::PerTurns,
            Scheduling::SharedResource,
            Scheduling::Batches,
            Scheduling::Inactive,
            Scheduling::Unrecognized,
        ]
        .into_iter()
        .map(name_policy)
        .collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 6);
        assert_eq!(name_policy(Scheduling::Fifo), POLICY_FIFO);
        assert_eq!(name_policy(Scheduling::Unrecognized), POLICY_UNKNOWN);
    }
}
