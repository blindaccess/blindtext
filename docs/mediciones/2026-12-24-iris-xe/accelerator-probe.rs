//! Times each run of Daniela's decoder on a device and compares its audio with the processor's.
//!
//! ```sh
//! accelerator_probe LIBRARY REFERENCE.onnx DECODER.onnx WIDTHS ROUNDS cpu
//! accelerator_probe LIBRARY REFERENCE.onnx DECODER.onnx WIDTHS ROUNDS PROVIDER PLUGIN KEY=VALUE [OPTION=VALUE...]
//! ```

use std::error::Error;
use std::ffi::CString;
use std::num::NonZeroU8;
use std::path::Path;
use std::time::{Duration, Instant};

use ffi_onnxruntime::{DataTensorOnnx, DeviceRequest, RuntimeOnnx, SessionOnnx, ThreadsSession};

const CHANNELS: usize = 192;
const THREADS: NonZeroU8 = NonZeroU8::new(2).unwrap();

// Fill a latent with repeatable values of normal size.
fn latent(width: usize) -> Vec<f32> {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    (0..CHANNELS * width)
        .map(|_| {
            let sum: f32 = (0..12)
                .map(|_| {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    (state >> 40) as f32 / 16_777_216.0
                })
                .sum();
            (sum - 6.0) * 0.667
        })
        .collect()
}

// Decode one latent and return the audio with the milliseconds that it took.
fn decode(session: &SessionOnnx<'_>, width: usize) -> Result<(Vec<f32>, f64), Box<dyn Error>> {
    let mut values = latent(width);
    let form = [1, i64::try_from(CHANNELS)?, i64::try_from(width)?];
    let start = Instant::now();
    let input = session.tensor(&form, DataTensorOnnx::Real(&mut values))?;
    let output = session.execute([(c"z", input)], c"output")?;
    let audio = output.view_f32()?.project_data.to_vec();
    Ok((audio, start.elapsed().as_secs_f64() * 1e3))
}

// Signal to difference ratio, in decibels.
fn likeness(reference: &[f32], other: &[f32]) -> f64 {
    let power = |values: &mut dyn Iterator<Item = f64>| values.map(|value| value * value).sum::<f64>();
    let signal = power(&mut reference.iter().map(|&value| f64::from(value)));
    let noise = power(&mut reference.iter().zip(other).map(|(&a, &b)| f64::from(a) - f64::from(b)));
    10.0 * (signal / noise.max(1e-30)).log10()
}

fn pair(text: &str) -> Result<(CString, CString), Box<dyn Error>> {
    let (key, value) = text.split_once('=').ok_or("expected KEY=VALUE")?;
    Ok((CString::new(key)?, CString::new(value)?))
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [library, original, model, widths, rounds, provider, device @ ..] = arguments.as_slice() else {
        return Err("missing arguments".into());
    };
    let widths = widths.split(',').map(str::parse).collect::<Result<Vec<usize>, _>>()?;
    let runtime = RuntimeOnnx::load_data(Path::new(library))?;
    let original = std::fs::read(original)?;
    let bytes = std::fs::read(model)?;
    let processor = runtime.create_environment(THREADS)?;
    let reference = processor.create_session(&original, ThreadsSession::SharedItems)?;
    let mut environment = runtime.create_environment(THREADS)?;
    if let [plugin, identity, options @ ..] = device {
        let identity = pair(identity)?;
        let options = options.iter().map(|text| pair(text)).collect::<Result<Vec<_>, _>>()?;
        let options: Vec<_> = options.iter().map(|(key, value)| (key.as_c_str(), value.as_c_str())).collect();
        let provider = CString::new(provider.as_str())?;
        environment.use_accelerator(DeviceRequest {
            library: Path::new(plugin),
            provider: &provider,
            identity: (&identity.0, &identity.1),
            options: &options,
        })?;
    }
    let start = Instant::now();
    let session = if device.is_empty() {
        environment.create_session(&bytes, ThreadsSession::SharedItems)?
    } else {
        environment.create_session_on_device(&bytes, &[])?
    };
    println!("session {:.0} ms", start.elapsed().as_secs_f64() * 1e3);
    let idle = std::env::var("PROBE_IDLE_MS").ok().map(|text| text.parse()).transpose()?.map(Duration::from_millis);
    let rounds = rounds.parse::<usize>()?;
    // The first run of each width includes its compilation, so it is told apart.
    let mut first = Vec::new();
    for &width in &widths {
        let (audio, elapsed) = decode(&session, width)?;
        first.push((elapsed, likeness(&decode(&reference, width)?.0, &audio)));
    }
    let mut times = vec![Vec::new(); widths.len()];
    for _ in 0..rounds {
        for (&width, times) in widths.iter().zip(&mut times) {
            if let Some(idle) = idle {
                std::thread::sleep(idle);
            }
            times.push(decode(&session, width)?.1);
        }
    }
    for ((width, (first, likeness)), times) in widths.iter().zip(first).zip(&mut times) {
        times.sort_by(f64::total_cmp);
        println!(
            "width {width}: median {:.1} ms, maximum {:.1} ms, {rounds} runs, first {first:.1} ms, likeness {likeness:.1} dB",
            times[times.len() / 2], times[times.len() - 1]
        );
    }
    Ok(())
}
