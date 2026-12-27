//! GNOME capture and real spoken help up to manual PCM; no physical output or latency.

#[cfg(target_os = "linux")]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(target_os = "linux")]
#[path = "keyboard_common/mod.rs"]
#[allow(dead_code)]
mod keyboard_common;
#[cfg(target_os = "linux")]
#[path = "support/pcm_learning.rs"]
mod pcm_learning;

#[cfg(target_os = "linux")]
#[path = "support/learning_probe.rs"]
mod linux;

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}
#[cfg(not(target_os = "linux"))]
fn main() {}
