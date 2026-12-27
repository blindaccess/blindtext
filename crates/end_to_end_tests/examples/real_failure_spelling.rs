//! Probe of an injected C failure on the second key, and recovery of the same engine.
#![forbid(unsafe_code)]
#[cfg(target_os = "linux")]
#[path = "support/real_failure_spelling.rs"]
mod probe;
#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    probe::execute()
}
#[cfg(not(target_os = "linux"))]
fn main() {}
