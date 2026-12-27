//! Probe of real calls and PCM, with no audio output or intelligibility measurements.
#![forbid(unsafe_code)]
#[cfg(target_os = "linux")]
#[path = "support/real_spelling.rs"]
mod probe;
#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    probe::execute()
}
#[cfg(not(target_os = "linux"))]
fn main() {}
