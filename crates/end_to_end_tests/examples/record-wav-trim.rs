//! Records to a 16-bit mono WAV what espeak delivers, with or without trimming the initial and
//! final silence, so that a person can hear that the trims do not eat sound.
//!
//! Usage: `cargo run --release -p end_to_end_tests --example record-wav-trim
//! [--no-trimming] [--no-final-trimming] [--final-pause-ms MS] [--maximum-pause-ms MS] [--presentation] [--script] FILE.wav`
//!
//! Without `--presentation` it records the usual three phrases, each preceded by 300 ms of digital
//! silence and the last followed by another 300: so the start of each phrase sounds equally
//! «isolated» with and without trimming, and the attack of the first consonant can be compared.
//! With `--presentation`, for each phrase it records the first part and its continuation («Aceptar,
//! botón» and «dos de cuarenta») as two consecutive commands, without digital silence in between:
//! the pause that is heard is the one left by the final trim.
//!
//! With `--script` it records five real presentations (first part and continuation, as two
//! consecutive orders) with one second of silence between them and prints, in order, the runs of
//! exact interior zeros: it serves to compare by ear the same text with different
//! `--maximum-pause-ms`.
//!
//! the engine goes through the same path as in the product (`Espeak::synthesize`), so what is
//! recorded is the pcm that the audio ring would receive. per phrase it prints how many samples of
//! initial and final silence (exact zeros) and how many in total arrived, and with `--presentation`
//! the pause between the two parts.
//!
//! espeak only supports one engine per process: to record the variants you must run it once for
//! each one.

#[cfg(target_os = "linux")]
mod recording {
    use std::error::Error;
    use std::fs::File;
    use std::io::{BufWriter, Write};
    use std::time::{Duration, Instant};

    use application_layer::SpeechEngine;
    use domain::Priority;
    use ffi_espeak::PreparationEspeak;
    use infrastructure_speech::{ConfigurationEspeak, Espeak};

    const PHRASES: [&str; 3] = ["Aceptar, botón", "Cancelar, botón", "texto"];
    const CONTINUATIONS: [&str; 3] = ["dos de cuarenta", "tres de cuarenta", "cuatro de cuarenta"];
    /// real presentations (first part and continuation) to compare the pause between segments by
    /// ear: checkbox, list item with position, text field, button and window with ancestor.
    const HYPHEN: [(&str, &str); 5] = [
        ("Recordar, casilla de verificación", "no marcada"),
        ("lista. Primera, elemento de lista", "uno de tres"),
        ("Nombre, campo de texto", "editable, obligatorio"),
        ("Aceptar, botón", "guarda los cambios"),
        (
            "Preferencias, ventana. General, grupo. Tema oscuro, casilla de verificación",
            "marcada",
        ),
    ];
    /// digital silence between one presentation and the next in the script, in milliseconds.
    const SILENCE_HYPHEN_MS: u32 = 1000;
    /// the longest time without any sample before the end of a phrase.
    const TIMEOUT_PHRASE: Duration = Duration::from_secs(5);
    /// more than any of these phrases has, at any frequency: an engine that never ends is stopped.
    const MAXIMUM_SAMPLES: usize = 60 * 48_000;
    const SAMPLES_PER_CHUNK: usize = 512;
    /// digital silence before each phrase and after the last one, in milliseconds.
    const SILENCE_MS: u32 = 300;

    /// what arrived of a phrase.
    struct Phrase {
        samples: Vec<i16>,
        silence_initial: usize,
        silence_final: usize,
        /// from the request, `launch` included, to the first PCM received.
        startup_ms: u64,
    }

    /// what was requested on the command line.
    // each boolean is a command-line option: there is no state to model with enums
    #[allow(clippy::struct_excessive_bools)]
    struct Options {
        trim_initial: bool,
        crop_final: bool,
        pause_final_ms: u64,
        pause_maximum_ms: Option<u64>,
        presentation: bool,
        hyphen: bool,
        file_path: String,
    }

    pub fn execute() -> Result<(), Box<dyn Error>> {
        let options = read_options()?;
        let configuration = configuration_of(&options);
        let preparation = PreparationEspeak::new()?;
        let mut engine = Espeak::make(preparation, configuration)?;
        let frequency = engine.frequency();
        if options.hyphen {
            return record_hyphen(&mut engine, frequency, &options.file_path);
        }
        let mut all = Vec::new();
        for (item_index, phrase) in PHRASES.iter().enumerate() {
            all.extend(quiet(frequency));
            let first_entry = receive_phrase(&mut engine, phrase)?;
            print_phrase(phrase, &first_entry);
            all.extend(first_entry.samples.iter().copied());
            if options.presentation {
                let continuation = receive_phrase(&mut engine, CONTINUATIONS[item_index])?;
                print_phrase(CONTINUATIONS[item_index], &continuation);
                let pause = first_entry.silence_final + continuation.silence_initial;
                let frequency_usize = usize::try_from(frequency).unwrap_or(usize::MAX);
                println!(
                    "pausa_entre_ms={}",
                    pause.saturating_mul(1000) / frequency_usize.max(1)
                );
                all.extend(continuation.samples.iter().copied());
            }
        }
        all.extend(quiet(frequency));
        write_wav(&options.file_path, frequency, &all)?;
        println!(
            "listo: {} ({} muestras a {frequency} Hz)",
            options.file_path,
            all.len()
        );
        Ok(())
    }

    /// the engine configuration as requested on the command line.
    fn configuration_of(options: &Options) -> ConfigurationEspeak {
        ConfigurationEspeak {
            trim_silence_initial: options.trim_initial,
            trim_silence_final: options.crop_final,
            pause_final: Duration::from_millis(options.pause_final_ms),
            pause_maximum: options.pause_maximum_ms.map(Duration::from_millis),
            ..ConfigurationEspeak::default()
        }
    }

    /// records the script to `file_path`: each presentation as two consecutive orders and one second of
    /// silence between presentations. per order it prints the runs of interior zeros of 10 samples
    /// or more, in milliseconds.
    fn record_hyphen(
        engine: &mut Espeak,
        frequency: u32,
        file_path: &str,
    ) -> Result<(), Box<dyn Error>> {
        let mut all = Vec::new();
        let per_second = usize::try_from(frequency)?;
        let pause = per_second * usize::try_from(SILENCE_HYPHEN_MS)? / 1000;
        for (first_entry, continuation) in HYPHEN {
            for phrase_text in [first_entry, continuation] {
                let phrase = receive_phrase(engine, phrase_text)?;
                let end_point = phrase.samples.len() - phrase.silence_final;
                let run_instances: Vec<usize> =
                    runs_of_zeros(&phrase.samples[phrase.silence_initial..end_point])
                        .iter()
                        .map(|samples| samples * 1000 / per_second)
                        .collect();
                println!("orden={phrase_text:?} corridas_interiores_ms={run_instances:?}");
                all.extend(phrase.samples.iter().copied());
            }
            all.extend(std::iter::repeat_n(0_i16, pause));
        }
        write_wav(file_path, frequency, &all)?;
        println!(
            "listo: {file_path} ({} muestras a {frequency} Hz)",
            all.len()
        );
        Ok(())
    }

    /// the length of each run of exact zeros of 10 samples or more.
    fn runs_of_zeros(samples: &[i16]) -> Vec<usize> {
        let mut run_instances = Vec::new();
        let mut zeros = 0;
        for demonstration in samples {
            if *demonstration == 0 {
                zeros += 1;
                continue;
            }
            if zeros >= 10 {
                run_instances.push(zeros);
            }
            zeros = 0;
        }
        run_instances
    }

    /// the numeric value that follows the `object_name` option.
    fn value_of(
        call_arguments: &mut impl Iterator<Item = String>,
        object_name: &str,
    ) -> Result<u64, Box<dyn Error>> {
        let number = call_arguments
            .next()
            .ok_or_else(|| format!("falta el valor de {object_name}"))?;
        Ok(number.parse()?)
    }

    /// stores in `options` the pause of the `object_name` option, with the value that comes after it.
    fn read_pause(
        options: &mut Options,
        object_name: &str,
        call_arguments: &mut impl Iterator<Item = String>,
    ) -> Result<(), Box<dyn Error>> {
        let pause_ms = value_of(call_arguments, object_name)?;
        if object_name == "--maximum-pause-ms" {
            options.pause_maximum_ms = Some(pause_ms);
        } else {
            options.pause_final_ms = pause_ms;
        }
        Ok(())
    }

    // Take the only file. Another one, or an option with a mistake, would take its place.
    fn name_file(options: &mut Options, argument: String) -> Result<(), Box<dyn Error>> {
        if argument.starts_with("--") || !options.file_path.is_empty() {
            return Err(format!("argumento de más: {argument}").into());
        }
        options.file_path = argument;
        Ok(())
    }

    fn read_options() -> Result<Options, Box<dyn Error>> {
        let mut options = Options {
            trim_initial: true,
            crop_final: true,
            pause_final_ms: 0,
            pause_maximum_ms: None,
            presentation: false,
            hyphen: false,
            file_path: String::new(),
        };
        let mut call_arguments = std::env::args().skip(1);
        while let Some(argument) = call_arguments.next() {
            match argument.as_str() {
                "--no-trimming" => options.trim_initial = false,
                "--no-final-trimming" => options.crop_final = false,
                "--presentation" => options.presentation = true,
                "--script" => options.hyphen = true,
                "--final-pause-ms" | "--maximum-pause-ms" => {
                    read_pause(&mut options, &argument, &mut call_arguments)?;
                }
                _ => name_file(&mut options, argument)?,
            }
        }
        if options.file_path.is_empty() {
            return Err("falta el archivo de salida (.wav)".into());
        }
        Ok(options)
    }

    fn print_phrase(phrase: &str, received_message: &Phrase) {
        println!(
            "frase={phrase:?} silencio_inicial={} silencio_final={} arranque_ms={} muestras={}",
            received_message.silence_initial,
            received_message.silence_final,
            received_message.startup_ms,
            received_message.samples.len()
        );
    }

    fn quiet(frequency: u32) -> impl Iterator<Item = i16> {
        let quantity = u64::from(frequency) * u64::from(SILENCE_MS) / 1000;
        (0..quantity).map(|_| 0_i16)
    }

    /// requests the phrase and gathers all the pcm until the end of synthesis.
    fn receive_phrase<E>(engine: &mut E, text: &str) -> Result<Phrase, Box<dyn Error>>
    where
        E: SpeechEngine,
        E::Error: Error + 'static,
    {
        receive_with(engine, text, Instant::now)
    }

    /// the same, with the clock of whoever asks.
    fn receive_with<E>(
        engine: &mut E,
        text: &str,
        now: impl Fn() -> Instant,
    ) -> Result<Phrase, Box<dyn Error>>
    where
        E: SpeechEngine,
        E::Error: Error + 'static,
    {
        let startup_state = now();
        let mut last_delivery = startup_state;
        engine.launch(text, Priority::Removal)?;
        let mut destination = [0.0_f32; SAMPLES_PER_CHUNK];
        let mut samples = Vec::new();
        let mut startup_layer = None;
        loop {
            let audio_chunk = engine.synthesize(&mut destination)?;
            if startup_layer.is_none() && audio_chunk.samples > 0 {
                startup_layer = Some(now().duration_since(startup_state));
            }
            samples.extend(
                destination[..audio_chunk.samples]
                    .iter()
                    .map(|m| to_integer(*m)),
            );
            if audio_chunk.completed_record {
                break;
            }
            if audio_chunk.samples > 0 {
                last_delivery = now();
            } else {
                std::thread::park_timeout(Duration::from_millis(1));
            }
            let is_late = now().duration_since(last_delivery) > TIMEOUT_PHRASE;
            if is_late || samples.len() > MAXIMUM_SAMPLES {
                return Err("la frase no terminó a tiempo".into());
            }
        }
        let startup_ms = startup_layer.map_or(u64::MAX, |wait_period| {
            u64::try_from(wait_period.as_millis()).unwrap_or(u64::MAX)
        });
        measured(samples, startup_ms)
            .ok_or_else(|| format!("la frase no tuvo sonido: {text:?}").into())
    }

    /// a phrase with its silences, or nothing if all of it is silence.
    fn measured(samples: Vec<i16>, startup_ms: u64) -> Option<Phrase> {
        if samples.iter().all(|sample| *sample == 0) {
            return None;
        }
        let silence_initial = samples.iter().take_while(|m| **m == 0).count();
        let silence_final = samples.iter().rev().take_while(|m| **m == 0).count();
        Some(Phrase {
            samples,
            silence_initial,
            silence_final,
            startup_ms,
        })
    }

    /// the inverse path of `i16 / 32768`: exact for what espeak delivers.
    #[allow(clippy::cast_possible_truncation)]
    fn to_integer(demonstration: f32) -> i16 {
        (demonstration * 32768.0).round().clamp(-32768.0, 32767.0) as i16
    }

    /// the 44-byte RIFF header of a 16-bit mono WAV with `bytes` bytes of samples.
    fn header_wav(frequency: u32, bytes: u32) -> Vec<u8> {
        let mut header_state = Vec::with_capacity(44);
        header_state.extend_from_slice(b"RIFF");
        header_state.extend_from_slice(&(36 + bytes).to_le_bytes());
        header_state.extend_from_slice(b"WAVEfmt ");
        header_state.extend_from_slice(&16_u32.to_le_bytes());
        header_state.extend_from_slice(&1_u16.to_le_bytes()); // pcm entero
        header_state.extend_from_slice(&1_u16.to_le_bytes()); // mono
        header_state.extend_from_slice(&frequency.to_le_bytes());
        header_state.extend_from_slice(&(frequency * 2).to_le_bytes()); // bytes per second
        header_state.extend_from_slice(&2_u16.to_le_bytes()); // bytes per frame
        header_state.extend_from_slice(&16_u16.to_le_bytes()); // bits per sample
        header_state.extend_from_slice(b"data");
        header_state.extend_from_slice(&bytes.to_le_bytes());
        header_state
    }

    fn write_wav(file_path: &str, frequency: u32, samples: &[i16]) -> Result<(), Box<dyn Error>> {
        let bytes = u32::try_from(samples.len() * 2)?;
        let mut file_item = BufWriter::new(File::create_new(file_path)?);
        file_item.write_all(&header_wav(frequency, bytes))?;
        for demonstration in samples {
            file_item.write_all(&demonstration.to_le_bytes())?;
        }
        file_item.flush()?;
        Ok(())
    }

    #[cfg(test)]
    mod test_suite {
        use std::convert::Infallible;
        use std::thread;

        use application_layer::ChunkSpeech;

        use super::*;

        /// An engine whose first sound is ready by the time `launch` returns, after a delay.
        struct SlowLaunch;

        impl SpeechEngine for SlowLaunch {
            type Error = Infallible;

            fn launch(&mut self, _: &str, _: Priority) -> Result<(), Infallible> {
                thread::sleep(Duration::from_millis(50));
                Ok(())
            }

            fn synthesize(&mut self, destination: &mut [f32]) -> Result<ChunkSpeech, Infallible> {
                destination[0] = 0.5;
                Ok(ChunkSpeech {
                    samples: 1,
                    completed_record: true,
                })
            }

            fn cancel(&mut self) -> Result<(), Infallible> {
                Ok(())
            }
        }

        /// An engine that gives a block in each of these seconds, and then ends or goes on for ever.
        struct Paced<'a> {
            clock: &'a std::cell::Cell<Instant>,
            steps: std::vec::IntoIter<usize>,
            is_endless: bool,
        }

        impl SpeechEngine for Paced<'_> {
            type Error = Infallible;

            fn launch(&mut self, _: &str, _: Priority) -> Result<(), Infallible> {
                Ok(())
            }

            fn synthesize(&mut self, destination: &mut [f32]) -> Result<ChunkSpeech, Infallible> {
                let step = self.steps.next();
                if !self.is_endless {
                    self.clock.set(self.clock.get() + Duration::from_secs(1));
                }
                let all = destination.len() * usize::from(self.is_endless);
                let samples = step.unwrap_or(all);
                destination[..samples].fill(0.5);
                Ok(ChunkSpeech {
                    samples,
                    completed_record: step.is_none() && !self.is_endless,
                })
            }

            fn cancel(&mut self) -> Result<(), Infallible> {
                Ok(())
            }
        }

        // A voice that goes on is not late, whatever moment its queue is empty in. One that stops is, and so
        // is one that never ends.
        #[test]
        fn only_a_voice_that_stops_or_never_ends_is_late() {
            let record = |steps: Vec<usize>, is_endless| {
                let clock = std::cell::Cell::new(Instant::now());
                let mut engine = Paced {
                    clock: &clock,
                    steps: steps.into_iter(),
                    is_endless,
                };
                receive_with(&mut engine, "texto", || clock.get())
                    .map(|phrase| phrase.samples.len())
                    .ok()
            };
            assert_eq!(record(vec![1, 1, 1, 1, 1, 1, 0, 1], false), Some(7));
            assert_eq!(record(vec![1, 0, 0, 0, 0, 0, 0, 1], false), None);
            assert_eq!(record(vec![], true), None);
        }

        #[test]
        fn the_startup_time_includes_the_request() -> Result<(), Box<dyn Error>> {
            assert!(receive_phrase(&mut SlowLaunch, "texto")?.startup_ms >= 50);
            Ok(())
        }
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    recording::execute()
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Esta grabación requiere Linux y espeak-ng.");
}
