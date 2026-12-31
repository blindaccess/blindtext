//! Daniela test inference with the PCM discarded.

use super::{AreaEncodingPiper, CostPiper, DecoderPiper, EncoderPiper};
use super::{ErrorDecoderPiper, ErrorEncoderPiper};

#[cfg(test)]
mod test_suite;

/// Inference or validation failure of the warm-up samples.
#[derive(Debug, thiserror::Error)]
pub enum ErrorWarmupPiper {
    #[error(transparent)]
    Encoder(#[from] ErrorEncoderPiper),
    #[error(transparent)]
    Decoder(#[from] ErrorDecoderPiper),
    #[error("piper.calentamiento_sin_sonidos")]
    WithoutSounds,
    #[error("piper.calentamiento_pcm_vacio")]
    PcmEmpty,
    #[error("piper.calentamiento_pcm_no_finito")]
    PcmNoFinite,
    #[error("piper.calentamiento_pcm_silencioso")]
    PcmSilent,
}

/// Warms up the prepared Daniela sessions with one sound of the voice.
///
/// Uses the scales from the encoder configuration and checks the PCM of the whole latent. Discards
/// the samples without sending them to a device. The ID area and the latent space belong to the
/// caller. ONNX Runtime may allocate memory during inference. It returns how long the device takes,
/// for the pace of the first phrase.
///
/// # Errors
///
/// Propagates encoding or decoding errors, for example an insufficient area. Rejects samples that
/// are empty, non-finite or entirely null.
pub fn warm_daniela(
    serializer: &EncoderPiper<'_>,
    message_decoder: &DecoderPiper<'_>,
    area: &mut AreaEncodingPiper<'_>,
    space_latent: &mut [f32],
) -> Result<CostPiper, ErrorWarmupPiper> {
    let sound = serializer
        .trial_sound()
        .ok_or(ErrorWarmupPiper::WithoutSounds)?;
    let latent = serializer.serialize(sound, area)?;
    message_decoder.rehearse(&latent, space_latent, validate_pcm)
}

fn validate_pcm(samples: &[f32]) -> Result<(), ErrorWarmupPiper> {
    if samples.is_empty() {
        return Err(ErrorWarmupPiper::PcmEmpty);
    }
    let mut there_is_signal = false;
    for &demonstration in samples {
        if !demonstration.is_finite() {
            return Err(ErrorWarmupPiper::PcmNoFinite);
        }
        there_is_signal |= demonstration != 0.0;
    }
    if !there_is_signal {
        return Err(ErrorWarmupPiper::PcmSilent);
    }
    Ok(())
}
