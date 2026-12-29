//! Effective scheduling policy of the calling thread: the one the system gave it, not the one
//! requested.
//!
//! They are two kernel queries that do not allocate, do not block and do not write logs: they can
//! be made from the audio callback thread. The `SCHED_*` code is returned as the system reports it;
//! the layer above interprets it.

use std::io;

/// What the kernel reports about a thread's scheduling.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PolicyThread {
    /// Code returned by `sched_getscheduler` (`SCHED_*`).
    pub source_code: i32,
    /// Scheduling priority returned by `sched_getparam`.
    pub precedence: i32,
}

/// Reads the effective policy and priority of the calling thread.
///
/// With identifier zero both queries refer to the thread making them, so the `tid` need not be
/// passed. It changes nothing in the process.
///
/// # Errors
/// Returns the system error if `sched_getscheduler` or `sched_getparam` fails.
pub fn policy_of_thread() -> io::Result<PolicyThread> {
    // SAFETY: sched_getscheduler only reads the policy of thread 0, which is the caller, and does
    // not touch process memory.
    let source_code = unsafe { libc::sched_getscheduler(0) };
    if source_code < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut parameters = libc::sched_param { sched_priority: 0 };
    // SAFETY: parameters is a valid, writable sched_param; the kernel initializes it entirely
    // before returning, and it is only read after the result is checked.
    let outcome = unsafe { libc::sched_getparam(0, &raw mut parameters) };
    if outcome < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(PolicyThread {
        source_code,
        precedence: parameters.sched_priority,
    })
}

/// Returns whether a thread of this process still has a normal policy.
#[must_use]
pub fn is_normal_policy(thread: u32) -> bool {
    libc::pid_t::try_from(thread).is_ok_and(|thread| {
        // SAFETY: sched_getscheduler only reads the policy of the thread passed by value.
        let policy = unsafe { libc::sched_getscheduler(thread) };
        policy & !libc::SCHED_RESET_ON_FORK == libc::SCHED_OTHER
    })
}

/// Bounds how long a real-time thread of this process may run without blocking.
///
/// # Errors
/// The kernel rejected the limit.
pub fn limit_real_time(budget: std::time::Duration) -> io::Result<()> {
    let microseconds = libc::rlim_t::try_from(budget.as_micros()).unwrap_or(libc::rlim_t::MAX);
    let limit = libc::rlimit {
        rlim_cur: microseconds,
        rlim_max: microseconds,
    };
    // SAFETY: setrlimit only reads one initialized rlimit during the call.
    if unsafe { libc::setrlimit(libc::RLIMIT_RTTIME, &raw const limit) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Lower the calling Linux thread's priority for optional background work.
///
/// # Errors
/// The kernel rejected the priority change.
pub fn lower_thread_priority() -> io::Result<()> {
    // SAFETY: on Linux PRIO_PROCESS with ID zero targets only the calling thread.
    if unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 19) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn reads_current_thread_policy() {
        let policy = policy_of_thread().unwrap();
        assert!(policy.source_code >= 0);
        assert!(policy.precedence >= 0);
    }

    // Lower one disposable worker's priority without changing its caller.
    #[test]
    fn background_priority_is_local_to_the_worker() {
        // SAFETY: getpriority reads only the current Linux thread's niceness.
        let original = unsafe { libc::getpriority(libc::PRIO_PROCESS, 0) };
        let worker = std::thread::spawn(|| {
            lower_thread_priority()?;
            // SAFETY: getpriority reads only this disposable worker's niceness.
            Ok::<_, io::Error>(unsafe { libc::getpriority(libc::PRIO_PROCESS, 0) })
        });
        assert_eq!(worker.join().unwrap().unwrap(), 19);
        // SAFETY: getpriority reads only the original thread's niceness.
        let after = unsafe { libc::getpriority(libc::PRIO_PROCESS, 0) };
        assert_eq!(after, original);
    }
}
