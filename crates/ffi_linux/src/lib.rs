//! Binding to `dlopen` to detect libraries, the evdev ioctl, uinput and tty, mmap, `sched_setattr`
//! (the thread's own slice), CPU affinity and prctl; and to `eventfd`, `epoll`, and a `timerfd` for
//! deadlines; and to unix sockets: non-blocking connection, sending and receiving with
//! `SCM_RIGHTS`, `poll` with an absolute deadline and, under the `measure_allocations` feature,
//! the counting allocator of the no-allocation tests.

// each `unsafe` block has a `// SAFETY:` comment above it with the invariant that upholds it.
#![allow(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]

/// System error code returned by this crate's operations.
#[cfg(target_os = "linux")]
pub use rustix::io::Errno;

#[cfg(unix)]
mod regular_file;

#[cfg(unix)]
pub use regular_file::{
    check_replaceable, open_only_name, open_private, open_regular, read_regular, replace_private,
};

#[cfg(target_os = "linux")]
mod socket_unix;

#[cfg(target_os = "linux")]
pub use socket_unix::SocketUnix;

#[cfg(target_os = "linux")]
mod reception_descriptors;

#[cfg(target_os = "linux")]
pub use reception_descriptors::{
    ErrorReception, MAX_DESCRIPTORS_RECEIVED, ResultReception, receive_descriptors,
};

#[cfg(target_os = "linux")]
mod transmit_descriptors;

#[cfg(target_os = "linux")]
pub use transmit_descriptors::{MAX_DESCRIPTORS_SENT, send_with_descriptors};

#[cfg(target_os = "linux")]
mod io_socket;

#[cfg(target_os = "linux")]
pub use io_socket::{InterestSocket, bytes_queued, receive_bytes, send_bytes, wait_socket};

#[cfg(target_os = "linux")]
mod counter_descriptor;
#[cfg(target_os = "linux")]
mod wait_events;

#[cfg(target_os = "linux")]
pub use wait_events::{Alarm, EventReady, MAX_EVENTS, WaitEpoll};

#[cfg(target_os = "linux")]
mod clock_deadline;

#[cfg(target_os = "linux")]
pub use clock_deadline::ClockTimeout;

#[cfg(target_os = "linux")]
mod affinity;

#[cfg(target_os = "linux")]
pub use affinity::{MaskCpu, mask_of_thread, set_thread};

#[cfg(target_os = "linux")]
mod time_slice;

#[cfg(target_os = "linux")]
pub use time_slice::{request_portion_of, request_portion_of_thread};

#[cfg(target_os = "linux")]
mod time_cpu;

#[cfg(target_os = "linux")]
pub use time_cpu::{monotonic_micros, time_cpu_of_thread};

#[cfg(target_os = "linux")]
mod thread_name;

#[cfg(target_os = "linux")]
pub use thread_name::{MAXIMUM_BYTES_NAME, name_a_thread};

#[cfg(target_os = "linux")]
mod policy_thread;

#[cfg(target_os = "linux")]
pub use policy_thread::{
    PolicyThread, is_normal_policy, limit_real_time, lower_thread_priority, policy_of_thread,
};

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod evdev_input;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
pub use evdev_input::{
    CapabilitiesInput, CaptureInput, DeviceInput, ErrorReadingInput, EventInputRaw,
    MAX_EVENTS_INPUT, StateKeysInput,
};

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod keyboard_leds;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
pub use keyboard_leds::{KeyboardLeds, read_keyboard_leds};

#[cfg(feature = "measure_allocations")]
mod counter_allocator;

#[cfg(feature = "measure_allocations")]
pub use counter_allocator::{
    AllocatorCounter, GuardCountThread, count_reservations, start_count_thread,
};

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod uinput_input;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
pub use uinput_input::{
    ConfigurationKeyboardVirtual, ErrorEmptyingVirtual, KeyboardVirtual, ResultEmptyingVirtual,
    StateKeyVirtual,
};

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod input_identity;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
pub use input_identity::{IdentityInput, input_identity};

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod input_changes;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
pub use input_changes::{ErrorChangesInput, ObserverChangesInput, StateChangesInput};

#[cfg(target_os = "linux")]
mod signals_termination;

#[cfg(target_os = "linux")]
pub use signals_termination::{
    SignalTermination, SignalsTermination, ignore_terminal_stops, is_termination_pending,
};

#[cfg(target_os = "linux")]
mod shared_library;

#[cfg(target_os = "linux")]
pub use shared_library::shared_library_available;
