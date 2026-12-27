//! Comparison of our own paths: uinput emission→reading of the full report.
#![forbid(unsafe_code)]
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[path = "support/reinjection_latency.rs"]
mod measurement;
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[path = "support/virtual_keyboards.rs"]
mod virtual_keyboards;
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
fn main() -> virtual_keyboards::Outcome<()> {
    measurement::execute()
}
#[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
fn main() {}
