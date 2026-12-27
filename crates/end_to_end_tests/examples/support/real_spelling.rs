//! Each phase ends before the next one; GDB can cross-check the native calls.
use application_layer::SpeechEngine;
use domain::{AlphabetPhonetic, Priority, SpellingMode};
use ffi_espeak::PreparationEspeak;
use infrastructure_speech::{ConfigurationEspeak, Espeak, start_spelling};
use messages::ALPHABET_PHONETIC_OACI;
use std::error::Error;
use std::io::{self, Write};
use std::time::{Duration, Instant};

type Outcome<T> = Result<T, Box<dyn Error>>;

pub fn execute() -> Outcome<()> {
    let preparation = PreparationEspeak::new_instance()?;
    let mut voice = Espeak::make(preparation, ConfigurationEspeak::default())?;
    let alphabet = AlphabetPhonetic::new_item(&ALPHABET_PHONETIC_OACI)?;
    phase(
        &mut voice,
        "ordinario",
        "aÑá ,e\u{301}",
        SpellingMode::Ordinary,
    )?;
    phase(
        &mut voice,
        "fonetico",
        "AbjXñá 2,e\u{301}",
        SpellingMode::Phonetic(alphabet),
    )?;
    phase(
        &mut voice,
        "alfabeto",
        "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
        SpellingMode::Phonetic(alphabet),
    )?;
    Ok(())
}

fn phase(
    voice: &mut Espeak,
    object_name: &str,
    spoken_text: &str,
    operation_mode: SpellingMode,
) -> Outcome<()> {
    println!("BT_PHASE_BEGIN {object_name}");
    io::stdout().flush()?;
    start_spelling(voice, spoken_text, Priority::Enqueue, operation_mode)?;
    let (samples, no_zero) = consume(voice)?;
    if samples == 0 || !no_zero {
        return Err(io::Error::other("deletreo.sin_pcm").into());
    }
    println!("BT_PHASE_END {object_name} muestras={samples} finito=true no_cero=true");
    io::stdout().flush()?;
    Ok(())
}

fn consume(voice: &mut Espeak) -> Outcome<(usize, bool)> {
    let upper_bound = Instant::now() + Duration::from_secs(30);
    let mut total = 0;
    let mut no_zero = false;
    let mut samples = [0.0; 257];
    loop {
        if Instant::now() >= upper_bound {
            return Err(io::Error::other("deletreo.plazo_pcm").into());
        }
        let audio_chunk = voice.synthesize(&mut samples)?;
        for demonstration in &samples[..audio_chunk.samples] {
            if !demonstration.is_finite() || !(-1.0..=1.0).contains(demonstration) {
                return Err(io::Error::other("deletreo.pcm_invalido").into());
            }
            no_zero |= *demonstration != 0.0;
        }
        total += audio_chunk.samples;
        if audio_chunk.completed_record {
            return Ok((total, no_zero));
        }
        if audio_chunk.samples == 0 {
            std::thread::park_timeout(Duration::from_millis(1));
        }
    }
}
