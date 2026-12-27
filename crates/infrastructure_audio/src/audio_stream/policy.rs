//! the scheduling policy the system gave to the audio callback thread, and its compact form in an
//! atomic of the control.
//!
//! the callback reads it only once, when it runs for the first time, and publishes it with a
//! relaxed atomic write. whoever consumes it decodes it later, outside the fast path. the goal of
//! an audio cycle is not sustained without real time, so whoever reads it may warn.

/// the `SCHED_*` codes of the Linux ABI that matter to classify the policy. they are fixed here as
/// own documented constants, so that this crate compiles and tests outside Linux.
const SCHED_OTHER: i32 = 0;
const SCHED_FIFO: i32 = 1;
const SCHED_RR: i32 = 2;
const SCHED_BATCH: i32 = 3;
const SCHED_IDLE: i32 = 5;
/// `SCHED_RESET_ON_FORK`: the kernel adds it to the code when the thread loses its policy when
/// creating children. it does not change the classification, but it must be removed before looking
/// at the code.
const SCHED_RESET_ON_FORK: i32 = 0x4000_0000;

/// the effective scheduling of the callback thread.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scheduling {
    /// `SCHED_FIFO`: real time, with fixed priority.
    Fifo,
    /// `SCHED_RR`: real time, round-robin.
    PerTurns,
    /// `SCHED_OTHER`: tiempo compartido.
    SharedResource,
    /// `SCHED_BATCH`: batch, without waking the idle processor.
    Batches,
    /// `SCHED_IDLE`: only when there is nothing better to do.
    Inactive,
    /// a code this reader does not know.
    Unrecognized,
}

impl Scheduling {
    /// classifies the code returned by `sched_getscheduler`, without the reset-on-fork flag.
    #[must_use]
    pub const fn from_code(source_code: i32) -> Self {
        match source_code & !SCHED_RESET_ON_FORK {
            SCHED_FIFO => Self::Fifo,
            SCHED_RR => Self::PerTurns,
            SCHED_BATCH => Self::Batches,
            SCHED_IDLE => Self::Inactive,
            SCHED_OTHER => Self::SharedResource,
            _ => Self::Unrecognized,
        }
    }

    /// `true` only for real-time policies: `SCHED_FIFO` and `SCHED_RR`.
    #[must_use]
    pub const fn is_time_real(self) -> bool {
        matches!(self, Self::Fifo | Self::PerTurns)
    }

    /// the number under which it is stored in the atomic; it is stable while the stream lives.
    const fn number(self) -> u64 {
        match self {
            Self::Fifo => 0,
            Self::PerTurns => 1,
            Self::SharedResource => 2,
            Self::Batches => 3,
            Self::Inactive => 4,
            Self::Unrecognized => 5,
        }
    }

    /// the scheduling that corresponds to a stored number, if it is a known one.
    const fn from_number(number: u64) -> Option<Self> {
        match number {
            0 => Some(Self::Fifo),
            1 => Some(Self::PerTurns),
            2 => Some(Self::SharedResource),
            3 => Some(Self::Batches),
            4 => Some(Self::Inactive),
            5 => Some(Self::Unrecognized),
            _ => None,
        }
    }
}

/// the effective policy and priority of the audio callback thread.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PolicyCallback {
    pub scheduling: Scheduling,
    pub precedence: i32,
}

impl PolicyCallback {
    /// `true` if the system gave real time to the callback thread.
    #[must_use]
    pub const fn is_time_real(self) -> bool {
        self.scheduling.is_time_real()
    }
}

/// reads the effective policy and priority of the calling thread. outside Linux there is nothing to
/// read: this reader's audio stream is Linux-only.
#[cfg(target_os = "linux")]
#[must_use]
pub(super) fn read_policy_effective() -> Option<PolicyCallback> {
    ffi_linux::policy_of_thread()
        .ok()
        .map(|policy| PolicyCallback {
            scheduling: Scheduling::from_code(policy.source_code),
            precedence: policy.precedence,
        })
}

/// outside Linux there is no policy to read.
#[cfg(not(target_os = "linux"))]
#[must_use]
pub(super) fn read_policy_effective() -> Option<PolicyCallback> {
    None
}

/// the slot is written: there was a callback and it published its policy.
const POLICY_LIST: u64 = 1;
const DISPLACEMENT_SCHEDULING: u32 = 1;
const MASK_SCHEDULING: u64 = 0b111;
const DISPLACEMENT_PRIORITY: u32 = 32;

/// stores the policy in a single number: scheduling and priority together.
#[must_use]
pub(super) fn encode_policy(policy: PolicyCallback) -> u64 {
    POLICY_LIST
        | (policy.scheduling.number() << DISPLACEMENT_SCHEDULING)
        | (u64::from(policy.precedence.cast_unsigned()) << DISPLACEMENT_PRIORITY)
}

/// recovers the stored policy; `None` while the callback has not run.
#[must_use]
pub(super) fn decode_policy(input_value: u64) -> Option<PolicyCallback> {
    if input_value & POLICY_LIST == 0 {
        return None;
    }
    let scheduling = (input_value >> DISPLACEMENT_SCHEDULING) & MASK_SCHEDULING;
    let precedence = u32::try_from(input_value >> DISPLACEMENT_PRIORITY).ok()?;
    Some(PolicyCallback {
        scheduling: Scheduling::from_number(scheduling)?,
        precedence: i32::from_ne_bytes(precedence.to_ne_bytes()),
    })
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn fifo_and_rr_are_realtime_policies_but_others_are_not() {
        assert!(Scheduling::from_code(SCHED_FIFO).is_time_real());
        assert!(Scheduling::from_code(SCHED_RR).is_time_real());
        for source_code in [SCHED_OTHER, SCHED_BATCH, SCHED_IDLE] {
            assert!(!Scheduling::from_code(source_code).is_time_real());
        }
    }

    #[test]
    fn unknown_code_is_not_realtime() {
        assert_eq!(Scheduling::from_code(7), Scheduling::Unrecognized);
        assert!(!Scheduling::from_code(7).is_time_real());
        assert!(!Scheduling::from_code(-1).is_time_real());
    }

    #[test]
    fn child_creation_restart_flag_does_not_change_classification() {
        for (source_code, scheduling) in [
            (SCHED_OTHER, Scheduling::SharedResource),
            (SCHED_FIFO, Scheduling::Fifo),
            (SCHED_RR, Scheduling::PerTurns),
        ] {
            assert_eq!(
                Scheduling::from_code(source_code | SCHED_RESET_ON_FORK),
                scheduling
            );
        }
    }

    #[test]
    fn encode_and_decode_preserve_everything() {
        for (source_code, scheduling) in [
            (SCHED_FIFO, Scheduling::Fifo),
            (SCHED_RR, Scheduling::PerTurns),
            (SCHED_OTHER, Scheduling::SharedResource),
            (SCHED_BATCH, Scheduling::Batches),
            (SCHED_IDLE, Scheduling::Inactive),
        ] {
            assert_eq!(Scheduling::from_code(source_code), scheduling);
            let policy = PolicyCallback {
                scheduling,
                precedence: 20,
            };
            assert_eq!(decode_policy(encode_policy(policy)), Some(policy));
        }
        for precedence in [0, 1, 99, -1, i32::MIN, i32::MAX] {
            let policy = PolicyCallback {
                scheduling: Scheduling::Fifo,
                precedence,
            };
            assert_eq!(decode_policy(encode_policy(policy)), Some(policy));
        }
    }

    #[test]
    fn no_callback_means_no_policy() {
        assert_eq!(decode_policy(0), None);
    }

    #[test]
    fn out_of_range_scheduling_value_is_not_decoded() {
        let input_value = POLICY_LIST | (6 << DISPLACEMENT_SCHEDULING);
        assert_eq!(decode_policy(input_value), None);
    }
}
