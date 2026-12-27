//! Compares the audio of short segments with the audio of the whole phrase, for several margins.
//!
//! It runs as an example of `infrastructure_speech`:
//! `margin_probe RUNTIME VOICE.json ENCODER DECODER`

use std::error::Error;
use std::num::{NonZeroU8, NonZeroUsize};
use std::path::Path;

use ffi_onnxruntime::{RuntimeOnnx, ThreadsSession};
use infrastructure_speech::piper::{
    AreaEncodingPiper, ConfigurationPiper, DecoderPiper, EncoderPiper, LatentPiper, SegmentPiper,
};

const PHRASES: [&str; 4] = [
    "sˈi.",
    "la βentˈana estˈa aβjˈeɾta.",
    "aɾtʃˈiβo.",
    "la βentˈana estˈa aβjˈeɾta. el koreˈo ʝeɣˈo estˈa maɲˈana. los dokumˈentos estˈan lˈistos pˈaɾa leˈeɾ.",
];
const FRAME: usize = 256;

/// Difference of a set of segments: mean square of the audio and of the error, and the worst ones.
#[derive(Default)]
struct Difference {
    signal: f64,
    error: f64,
    peak: f32,
    worst: f64,
}

fn power(samples: impl Iterator<Item = f32>) -> f64 {
    samples.map(|sample| f64::from(sample).powi(2)).sum()
}

// Decode the phrase in segments and add up how much they differ from the whole one.
fn compare(
    decoder: &DecoderPiper<'_>,
    latent: &LatentPiper<'_>,
    whole: &[f32],
    space: &mut [f32],
    difference: &mut Difference,
) -> Result<(), Box<dyn Error>> {
    let pictures = NonZeroUsize::new(16).ok_or("empty segment")?;
    for start in (0..latent.form().pictures).step_by(pictures.get()) {
        let segment = SegmentPiper { startup_state: start, pictures };
        decoder.decode_segment(latent, segment, space, |pcm| {
            let same = &whole[start * FRAME..start * FRAME + pcm.len()];
            let errors = || pcm.iter().zip(same).map(|(a, b)| a - b);
            let (signal, error) = (power(same.iter().copied()), power(errors()));
            difference.signal += signal;
            difference.error += error;
            difference.peak = errors().fold(difference.peak, |peak, error| peak.max(error.abs()));
            // Only the segments with voice have a level to compare with.
            if signal / same.len() as f64 > 1.0e-4 {
                difference.worst = difference.worst.max(error / signal);
            }
        })?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [runtime, json, encoder, decoder] = args.as_slice() else {
        return Err("margin_probe RUNTIME VOICE.json ENCODER DECODER".into());
    };
    let configuration = ConfigurationPiper::desde_json(&std::fs::read(json)?)?;
    let (encoder, decoder) = (std::fs::read(encoder)?, std::fs::read(decoder)?);
    let runtime = RuntimeOnnx::load_data(Path::new(runtime))?;
    let environment = runtime.create_environment(NonZeroU8::MIN.saturating_add(3))?;
    let shared = ThreadsSession::SharedItems;
    let encoder = EncoderPiper::prepare(&environment, &encoder, &configuration, shared)?;
    let mut ids = vec![0; 4096];
    let mut space = vec![0.0; 192 * 2048];
    let decoders = [2, 4, 6, 8, 10, 12, 13, 14, 16]
        .map(|margin| (margin, DecoderPiper::prepare_daniela(&environment, &decoder, shared, margin)));
    let mut differences = decoders.each_ref().map(|_| Difference::default());
    for phrase in PHRASES {
        let mut area = AreaEncodingPiper::new_instance(&mut ids);
        let latent = encoder.serialize(phrase, &mut area)?;
        let everything = SegmentPiper {
            startup_state: 0,
            pictures: NonZeroUsize::new(latent.form().pictures).ok_or("empty phrase")?,
        };
        for ((_, decoder), difference) in decoders.iter().zip(&mut differences) {
            let decoder = decoder.as_ref().map_err(ToString::to_string)?;
            let whole = decoder.decode_segment(&latent, everything, &mut space, <[f32]>::to_vec)?;
            compare(decoder, &latent, &whole, &mut space, difference)?;
        }
    }
    for ((margin, _), difference) in decoders.iter().zip(&differences) {
        println!(
            "margin {margin}: error {:.1} dB below the voice, {:.1} dB in the worst segment, peak {:.6}",
            10.0 * (difference.signal / difference.error).log10(),
            -10.0 * difference.worst.log10(),
            difference.peak
        );
    }
    Ok(())
}
