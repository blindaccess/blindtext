//! The capacity of the audio ring that a measurement pretends to have.

/// Reads the capacity in samples, or gives the usual one if nobody chose another. Without capacity
/// the sound is only taken as fast as it plays.
pub(crate) fn ring_capacity(argument: Option<&str>, usual: f64) -> Result<f64, String> {
    let Some(text) = argument else {
        return Ok(usual);
    };
    text.parse()
        .ok()
        .filter(|capacity: &f64| capacity.is_finite() && *capacity >= 0.0)
        .ok_or_else(|| format!("the ring needs a number of samples, not {text}"))
}
