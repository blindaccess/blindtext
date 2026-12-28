//! Checks that a voice that was cut gives nothing of the phrase before.

use std::error::Error;
use std::io;
use std::time::{Duration, Instant};

use application_layer::SpeechEngine;
use infrastructure_speech::Espeak;

/// Reads until the cut order ends. An empty reading alone may only be a pause of the synthesis.
pub(crate) fn check_cancelled(engine: &mut Espeak) -> Result<(), Box<dyn Error>> {
    let limit = Instant::now() + Duration::from_secs(5);
    let mut samples = [0.0; 256];
    while Instant::now() < limit {
        let chunk = engine.synthesize(&mut samples)?;
        if chunk.samples != 0 {
            return Err(io::Error::other("voice.not_cancelled").into());
        }
        if chunk.completed_record {
            return Ok(());
        }
        std::thread::park_timeout(Duration::from_millis(1));
    }
    Err(io::Error::other("voice.cut_without_end").into())
}
