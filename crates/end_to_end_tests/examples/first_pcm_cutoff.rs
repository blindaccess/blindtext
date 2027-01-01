//! Measures how long the first espeak PCM takes after cutting the previous phrase, without
//! pipewire.
//!
//! Reproduces what the `speak-focus` loop does with the voice: it cuts (`ControlSpeech::cut_off`),
//! sends the new phrase (`launch` with `Interrupt`) and takes out PCM with `synthesize`. The
//! consumption imitates an 8192-sample audio ring that empties in real time, so the worker feels
//! the same backpressure as with the pipewire stream. It does not measure the audio: it measures
//! from the command to the first chunk with samples that `synthesize` returns.
//!
//! Usage: `cargo run --release -p end_to_end_tests --example first_pcm_cutoff [rounds]
//! [pause_ms] [ring]` the pause between phrases is fixed (500 ms by default, as in the test
//! application) or, with `0`, random between 0 and 1200 ms. `ring` is the samples the simulated
//! consumption accepts all at once when each phrase starts (8192 by default); with `0` the espeak
//! worker waits for room in its ring for about 350 ms, and a cut during that time tests the
//! backpressure. It prints one line per phrase (`cutoff: ...`) and a summary per phrase.

#[cfg(any(target_os = "linux", test))]
#[path = "support/measured_pause.rs"]
mod measured_pause;
#[cfg(any(target_os = "linux", test))]
#[path = "support/measured_rounds.rs"]
mod measured_rounds;
#[cfg(target_os = "linux")]
#[path = "support/ring_capacity.rs"]
mod ring_capacity;

#[cfg(target_os = "linux")]
mod measurement {
    use std::error::Error;
    use std::thread;
    use std::time::{Duration, Instant};

    use application_layer::SpeechEngine;
    use domain::Priority;
    use ffi_espeak::PreparationEspeak;
    use infrastructure_speech::{ConfigurationEspeak, Espeak};

    use super::measured_pause::measured_pause;
    use super::measured_rounds::measured_rounds;
    use super::ring_capacity::ring_capacity;

    const PHRASES: [&str; 3] = ["Aceptar, botón", "Cancelar, botón", "texto"];
    /// Samples that fit in the loop's audio ring (128 blocks of 64).
    const RING_AUDIO: f64 = 8192.0;
    const TIMEOUT_FIRST_PCM: Duration = Duration::from_secs(2);
    const SAMPLES_PER_CHUNK: usize = 512;

    /// What was measured for a phrase.
    struct Measurement {
        phrase: usize,
        from_previous_ms: f64,
        first_pcm_us: f64,
    }

    /// What was asked for on the command line.
    struct Request {
        rounds: usize,
        fixed_pause: Option<Duration>,
        ring: f64,
    }

    // Read everything before the engine starts.
    fn read_request(mut call_arguments: impl Iterator<Item = String>) -> Result<Request, String> {
        Ok(Request {
            rounds: measured_rounds(call_arguments.next().as_deref())?,
            fixed_pause: measured_pause(call_arguments.next().as_deref())?,
            ring: ring_capacity(call_arguments.next().as_deref(), RING_AUDIO)?,
        })
    }

    pub fn execute() -> Result<(), Box<dyn Error>> {
        let Request {
            rounds,
            fixed_pause,
            ring,
        } = read_request(std::env::args().skip(1))?;
        let preparation = PreparationEspeak::new()?;
        let mut engine = Espeak::make(preparation, ConfigurationEspeak::default())?;
        let frequency = f64::from(engine.frequency());
        let control = engine.control();
        let mut randomness = 0x2545_F491_4F6C_DD1D_u64;
        let mut measured_values = Vec::new();
        measured_values.try_reserve(rounds)?;
        let mut previous: Option<Instant> = None;
        for turnaround in 0..rounds {
            let phrase = turnaround % PHRASES.len();
            control.cut_off()?;
            let order = Instant::now();
            engine.launch(PHRASES[phrase], Priority::Interrupt)?;
            let from_previous_ms = previous.map_or(0.0, |prior_entry| {
                order.duration_since(prior_entry).as_secs_f64() * 1e3
            });
            previous = Some(order);
            let initial = remove_passive(
                &mut engine,
                order,
                (frequency, ring),
                fixed_pause,
                &mut randomness,
            )?;
            measured_values.push(Measurement {
                phrase,
                from_previous_ms,
                first_pcm_us: initial,
            });
        }
        print_output(&measured_values);
        Ok(())
    }

    /// Takes out PCM like the loop does until this phrase's pause is met; returns the microseconds
    /// from the command to the first chunk with samples.
    fn remove_passive(
        engine: &mut Espeak,
        order: Instant,
        (frequency, ring): (f64, f64),
        fixed_pause: Option<Duration>,
        randomness: &mut u64,
    ) -> Result<f64, Box<dyn Error>> {
        let pause = fixed_pause.unwrap_or_else(|| {
            *randomness = following(*randomness);
            Duration::from_micros(*randomness % 1_200_000)
        });
        let mut destination = [0.0_f32; SAMPLES_PER_CHUNK];
        let mut consumed_items = 0.0_f64;
        let mut initial = None;
        while order.elapsed() < pause || initial.is_none() {
            // Also while there is no place for more sound.
            if order.elapsed() > TIMEOUT_FIRST_PCM && initial.is_none() {
                return Err("no llegó pcm".into());
            }
            let allowed_item = ring + order.elapsed().as_secs_f64() * frequency;
            if consumed_items + 1.0 > allowed_item {
                thread::yield_now();
                continue;
            }
            // no more than what the output has already taken
            let room = room_for(allowed_item - consumed_items);
            let audio_chunk = engine.synthesize(&mut destination[..room])?;
            if audio_chunk.samples > 0 {
                initial.get_or_insert(order.elapsed());
                #[allow(clippy::cast_precision_loss)]
                {
                    consumed_items += audio_chunk.samples as f64;
                }
            }
            // nothing else comes of this phrase, so there is nothing to ask for
            if audio_chunk.completed_record && initial.is_some() {
                thread::sleep(pause.saturating_sub(order.elapsed()));
                break;
            }
            thread::yield_now();
        }
        Ok(initial.map_or(f64::NAN, |t| t.as_secs_f64() * 1e6))
    }

    // The whole samples that fit now, at most one chunk.
    fn room_for(free: f64) -> usize {
        let fits = |samples: &u16| f64::from(*samples) <= free;
        let whole = (1..=u16::MAX).take(SAMPLES_PER_CHUNK).take_while(fits);
        whole.count()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_ring_with_one_place_takes_one_sample() {
            for (free, room) in [(0.5, 0), (1.0, 1), (1.9, 1), (300.0, 300), (9_000.0, 512)] {
                assert_eq!(room_for(free), room);
            }
        }
    }

    fn print_output(measured_values: &[Measurement]) {
        for metric in measured_values {
            println!(
                "corte: frase={} desde_anterior_ms={:.1} primer_pcm_us={:.0}",
                metric.phrase, metric.from_previous_ms, metric.first_pcm_us
            );
        }
        for (item_index, phrase) in PHRASES.iter().enumerate() {
            let mut sequence_set: Vec<f64> = measured_values
                .iter()
                .filter(|m| m.phrase == item_index && m.first_pcm_us.is_finite())
                .map(|m| m.first_pcm_us)
                .collect();
            summarize(phrase, &mut sequence_set);
        }
    }

    fn summarize(phrase: &str, sequence_set: &mut [f64]) {
        sequence_set.sort_by(f64::total_cmp);
        let (Some(first_element), Some(last_entry)) = (sequence_set.first(), sequence_set.last())
        else {
            return;
        };
        let range_extent =
            |p: usize| sequence_set[((p * sequence_set.len()).div_ceil(100)).max(1) - 1];
        println!(
            "resumen: frase=\"{phrase}\" n={} min={first_element:.0} p50={:.0} p95={:.0} max={last_entry:.0} (us)",
            sequence_set.len(),
            range_extent(50),
            range_extent(95)
        );
    }

    /// xorshift64.
    const fn following(mut current_status: u64) -> u64 {
        current_status ^= current_status << 13;
        current_status ^= current_status >> 7;
        current_status ^= current_status << 17;
        current_status
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    measurement::execute()
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Esta medición requiere Linux y espeak-ng.");
}
