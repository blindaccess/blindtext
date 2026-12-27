//! CPU time spent by the calling thread (`CLOCK_THREAD_CPUTIME_ID`). It serves to measure how much
//! a spinning wait costs. It does not allocate nor block. Without `unsafe`: `rustix` does it.

use std::time::Duration;

use rustix::time::{ClockId, clock_gettime};

/// Read the monotonic timestamp expected by the service manager.
#[must_use]
pub fn monotonic_micros() -> i128 {
    let time = clock_gettime(ClockId::Monotonic);
    i128::from(time.tv_sec) * 1_000_000 + i128::from(time.tv_nsec) / 1_000
}

/// CPU time of the calling thread since it was born.
#[must_use]
pub fn time_cpu_of_thread() -> Duration {
    let hour = clock_gettime(ClockId::ThreadCPUTime);
    let seconds = u64::try_from(hour.tv_sec).unwrap_or(0);
    let nanos = u32::try_from(hour.tv_nsec).unwrap_or(0);
    Duration::new(seconds, nanos)
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn cpu_time_increases_while_working() {
        let before = time_cpu_of_thread();
        let mut summed_total = 0_u64;
        for number in 0..2_000_000_u64 {
            summed_total = std::hint::black_box(summed_total.wrapping_add(number));
        }
        assert!(time_cpu_of_thread() > before, "{summed_total}");
    }
}
