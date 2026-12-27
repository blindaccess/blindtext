//! Measures from the voice command to the first non-null PCM in the callback.

#[cfg(target_os = "linux")]
#[path = "support/first_pcm.rs"]
mod measurement;

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    measurement::execute()
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Esta medición requiere Linux y PipeWire.");
}
