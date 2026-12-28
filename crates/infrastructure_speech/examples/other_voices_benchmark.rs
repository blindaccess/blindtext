//! Time Kokoro and Supertonic with inputs from `prepare.py`.

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "support/regular_file.rs"]
mod regular_file;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "other_voices_benchmark/voices.rs"]
mod voices;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod benchmark {
    use std::error::Error;
    use std::fs;
    use std::io::Write as _;
    use std::num::{NonZeroU8, NonZeroU16};
    use std::path::Path;
    use std::time::Instant;

    use ffi_onnxruntime::{EnvironmentOnnx, RuntimeOnnx};

    use super::voices::{Kokoro, Supertonic, Voice};

    const PHRASES: [&str; 3] = ["short", "button", "line"];
    const WARMUPS: usize = 3;
    const USE: &str = "use: other_voices_benchmark RUNTIME kokoro|supertonic-STEPS \
                       MODELS INPUTS THREADS REPETITIONS [WAV_FOLDER]";

    // Read the arguments and choose the voice.
    pub(super) fn run() -> Result<(), Box<dyn Error>> {
        let arguments: Vec<String> = std::env::args().skip(1).collect();
        let [
            library,
            voice,
            models,
            inputs,
            threads,
            repetitions,
            wav @ ..,
        ] = arguments.as_slice()
        else {
            return Err(USE.into());
        };
        let (models, inputs) = (Path::new(models), Path::new(inputs));
        // At least one, and never so many that the warmups do not fit.
        let repetitions: NonZeroU16 = repetitions.parse()?;
        let runtime = RuntimeOnnx::load_data(Path::new(library))?;
        let environment: EnvironmentOnnx<'_> =
            runtime.create_environment(threads.parse::<NonZeroU8>()?)?;
        let files = Files::read(voice, models)?;
        let start = Instant::now();
        let voice: Box<dyn Voice + '_> = match voice.split_once('-') {
            Some(("supertonic", steps)) => Box::new(Supertonic::new(
                &environment,
                &files.0,
                inputs,
                steps.parse()?,
            )?),
            _ => Box::new(Kokoro::new(&environment, &files.0)?),
        };
        eprintln!("load_ms {}", start.elapsed().as_millis());
        measure(
            voice.as_ref(),
            inputs,
            repetitions.get().into(),
            wav.first().map(Path::new),
        )
    }

    // Keep the models alive while their sessions borrow them.
    struct Files(Vec<Vec<u8>>);

    impl Files {
        fn read(voice: &str, folder: &Path) -> Result<Self, Box<dyn Error>> {
            let names: &[&str] = if voice == "kokoro" {
                &["kokoro-82m-streaming-b96-fp16"]
            } else {
                &[
                    "duration_predictor",
                    "text_encoder",
                    "vector_estimator",
                    "vocoder",
                ]
            };
            let read =
                |name: &&str| super::regular_file::read(folder.join(format!("onnx__{name}.onnx")));
            Ok(Self(names.iter().map(read).collect::<Result<_, _>>()?))
        }
    }

    // Print one line for each phrase and repetition.
    fn measure(
        voice: &dyn Voice,
        inputs: &Path,
        repetitions: usize,
        wav: Option<&Path>,
    ) -> Result<(), Box<dyn Error>> {
        println!("phrase,repetition,first_pcm_ns,audio_ms");
        for phrase in PHRASES {
            for repetition in 0..WARMUPS + repetitions {
                let start = Instant::now();
                let samples = voice.speak(&inputs.join(phrase))?;
                let elapsed = start.elapsed().as_nanos();
                // a voice that says nothing has no first sound to measure
                let is_sound = |sample: &f32| sample.abs() > 0.0;
                if !samples.iter().all(|sample| sample.is_finite()) || !samples.iter().any(is_sound)
                {
                    return Err(format!("{phrase}: the voice gave no sound").into());
                }
                let audio = samples.len() * 1000 / voice.frequency() as usize;
                if repetition >= WARMUPS {
                    println!("{phrase},{},{elapsed},{audio}", repetition - WARMUPS + 1);
                } else if let Some(folder) = wav.filter(|_| repetition == 0) {
                    write_wav(
                        &folder.join(format!("{phrase}.wav")),
                        &samples,
                        voice.frequency(),
                    )?;
                }
            }
        }
        Ok(())
    }

    // Save the phrase as 32-bit float mono, never over a file that is there.
    fn write_wav(path: &Path, samples: &[f32], frequency: u32) -> Result<(), Box<dyn Error>> {
        let size = u32::try_from(samples.len() * 4)?;
        let mut file = Vec::with_capacity(samples.len() * 4 + 44);
        file.extend_from_slice(b"RIFF");
        file.extend_from_slice(&(size + 36).to_le_bytes());
        file.extend_from_slice(b"WAVEfmt \x10\0\0\0\x03\0\x01\0");
        file.extend_from_slice(&frequency.to_le_bytes());
        file.extend_from_slice(&(frequency * 4).to_le_bytes());
        file.extend_from_slice(b"\x04\0\x20\0data");
        file.extend_from_slice(&size.to_le_bytes());
        file.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
        let mut output = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        Ok(output.write_all(&file)?)
    }

    #[cfg(test)]
    mod test_suite {
        // A recording of the user stays as it was.
        #[test]
        fn a_recording_that_exists_is_not_replaced() {
            let folder = tempfile::tempdir().expect("folder");
            let path = folder.path().join("short.wav");
            std::fs::write(&path, "kept").expect("recording");
            assert!(super::write_wav(&path, &[0.5], 24_000).is_err());
            assert_eq!(std::fs::read(&path).expect("recording"), b"kept");
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    return benchmark::run();
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    Err("the voices are only measured on Linux and macOS".into())
}
