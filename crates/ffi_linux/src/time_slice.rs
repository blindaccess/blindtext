//! CPU slice requested by the calling thread (`sched_setattr` with `sched_runtime` in the normal
//! policy, Linux 6.12 or later).
//!
//! With EEVDF, a thread that wakes on a CPU busy with another normal thread may wait for the other
//! to exhaust its slice (2.1 ms by default in the virtual machine) before running. A thread with a
//! shorter slice has a closer virtual deadline and, with `PREEMPT_SHORT`, preempts the one running
//! when it wakes. It requires no privilege: it does not change the policy nor the priority, which
//! are read with `sched_getattr` and written back as they were. Threads this one creates later
//! inherit the slice. It is used at mount time, not on the fast path.

use std::time::Duration;

use crate::Errno;

/// `struct sched_attr` of the kernel, version 1 (56 bytes).
#[repr(C)]
#[derive(Default)]
struct AttributesScheduling {
    size: u32,
    sched_policy: u32,
    sched_flags: u64,
    sched_nice: i32,
    sched_priority: u32,
    sched_runtime: u64,
    sched_deadline: u64,
    sched_period: u64,
    sched_util_min: u32,
    sched_util_max: u32,
}

/// Size declared to the kernel; fits in `u32` without loss.
const SIZE: u32 = 56;

/// `SCHED_FLAG_RESET_ON_FORK`.
const RESET_ON_FORK: u64 = 1;

/// Requests a CPU slice of this duration for the calling thread. The kernel bounds it between 0.1
/// ms and 100 ms.
///
/// # Errors
/// Returns the system error: `EINVAL` on a kernel that does not support own slices, or if the
/// thread is not in the normal policy.
pub fn request_portion_of_thread(time_slice: Duration) -> Result<(), Errno> {
    request_portion_of(0, time_slice)
}

/// Requests the slice for one thread of this process. Identifier zero is the calling thread.
///
/// # Errors
/// The same errors as [`request_portion_of_thread`], or `ESRCH` when the thread ended.
pub fn request_portion_of(thread: u32, time_slice: Duration) -> Result<(), Errno> {
    request_through(thread, time_slice, read_attributes, write_attributes)
}

// Reads the attributes of the thread and writes them back with only the slice changed.
fn request_through(
    thread: u32,
    time_slice: Duration,
    read: impl FnOnce(u32) -> Result<AttributesScheduling, Errno>,
    write: impl FnOnce(u32, &AttributesScheduling) -> Result<(), Errno>,
) -> Result<(), Errno> {
    let mut attributes = read(thread)?;
    attributes.size = SIZE;
    // Only a privileged process may clear reset-on-fork once a service set it.
    attributes.sched_flags &= RESET_ON_FORK;
    attributes.sched_runtime = u64::try_from(time_slice.as_nanos()).unwrap_or(u64::MAX);
    write(thread, &attributes)
}

// The scheduling attributes that the kernel has for the thread.
fn read_attributes(thread: u32) -> Result<AttributesScheduling, Errno> {
    let mut attributes = AttributesScheduling {
        size: SIZE,
        ..AttributesScheduling::default()
    };
    // SAFETY: attributes is a sched_attr of SIZE bytes, writable and aligned; the kernel writes at
    // most SIZE bytes. The zero identifier is the calling thread; another identifier is passed by
    // value.
    let fetched_value = unsafe {
        libc::syscall(
            libc::SYS_sched_getattr,
            thread,
            &raw mut attributes,
            SIZE,
            0,
        )
    };
    if fetched_value < 0 {
        return Err(last_error());
    }
    Ok(attributes)
}

// Hands the attributes of the thread back to the kernel.
fn write_attributes(thread: u32, attributes: &AttributesScheduling) -> Result<(), Errno> {
    // SAFETY: attributes is a valid sched_attr of SIZE bytes with size set; the kernel only reads
    // it. The zero identifier is the calling thread.
    let written = unsafe {
        libc::syscall(
            libc::SYS_sched_setattr,
            thread,
            std::ptr::from_ref(attributes),
            0,
        )
    };
    if written < 0 {
        return Err(last_error());
    }
    Ok(())
}

// The error of the system call that has just failed.
fn last_error() -> Errno {
    Errno::from_raw_os_error(std::io::Error::last_os_error().raw_os_error().unwrap_or(0))
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn attribute_measures_its_declared_value() {
        assert_eq!(
            std::mem::size_of::<AttributesScheduling>(),
            usize::try_from(SIZE).unwrap()
        );
    }

    #[test]
    fn new_thread_requests_its_cpu_quota_or_kernel_rejects_with_einval() {
        let outcome = std::thread::spawn(|| request_portion_of_thread(Duration::from_micros(200)))
            .join()
            .unwrap();
        assert!(matches!(outcome, Ok(()) | Err(Errno::INVAL)), "{outcome:?}");
    }

    #[test]
    fn the_chosen_thread_gets_the_slice_and_keeps_its_policy() {
        // the caller, which is the thread zero, has other attributes
        let found = |thread| {
            Ok(AttributesScheduling {
                sched_policy: if thread == 41 { 3 } else { 0 },
                sched_nice: -5,
                sched_priority: 7,
                sched_flags: RESET_ON_FORK | 2,
                sched_runtime: 3_000_000,
                ..AttributesScheduling::default()
            })
        };
        let mut writes = Vec::new();
        let outcome = request_through(41, Duration::from_micros(200), found, |thread, sent| {
            writes.push((
                thread,
                (sent.size, sent.sched_runtime, sent.sched_flags),
                (sent.sched_policy, sent.sched_nice, sent.sched_priority),
            ));
            Ok(())
        });
        assert_eq!(outcome, Ok(()));
        assert_eq!(writes, [(41, (SIZE, 200_000, RESET_ON_FORK), (3, -5, 7))]);
        // without knowing what the thread has, nothing is written
        let gone = request_through(
            41,
            Duration::from_micros(200),
            |_| Err(Errno::SRCH),
            |_, _| panic!("something was written"),
        );
        assert_eq!(gone, Err(Errno::SRCH));
    }
}
