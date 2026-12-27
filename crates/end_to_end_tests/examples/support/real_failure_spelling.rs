//! Requires controlled external injection; without it must reject a successful end.
use std::error::Error;
use std::io::{self, Write};
use std::time::{Duration, Instant};

use application_layer::SpeechEngine;
use domain::{Priority, SpellingMode};
use ffi_espeak::{ErrorEspeak, PreparationEspeak};
use infrastructure_speech::{ConfigurationEspeak, ErrorEngineSpeech, Espeak, start_spelling};

const ENCODING_UNKNOWN: i32 = 0x1000_10ff;
type Outcome<T> = Result<T, Box<dyn Error>>;

pub fn execute() -> Outcome<()> {
    let preparation = PreparationEspeak::new_instance()?;
    let mut voice = Espeak::make(preparation, ConfigurationEspeak::default())?;
    indicator("BT_PHASE_BEGIN fallo texto=abc id=1")?;
    start_spelling(&mut voice, "abc", Priority::Enqueue, SpellingMode::Ordinary)?;
    wait_notice(&mut voice)?;
    indicator("BT_FAULT_NOTICE id=1 estado=268439807 operacion=sintetizar_tecla")?;
    recover_speech(&mut voice)
}

fn recover_speech(voice: &mut Espeak) -> Outcome<()> {
    indicator("BT_PHASE_BEGIN recuperacion texto=z id=2")?;
    start_spelling(voice, "z", Priority::Enqueue, SpellingMode::Ordinary)?;
    let samples = consume_recovery(voice)?;
    check_without_duplicates(voice)?;
    indicator(&format!(
        "BT_PHASE_END recuperacion muestras={samples} finito=true no_cero=true"
    ))?;
    indicator("BT_FAULT_DONE avisos=1 duplicados=0")
}

fn wait_notice(voice: &mut Espeak) -> Outcome<()> {
    let upper_bound = Instant::now() + Duration::from_secs(30);
    let mut samples = [0.0; 257];
    loop {
        check_timeout(upper_bound)?;
        match voice.synthesize(&mut samples) {
            Err(ErrorEngineSpeech::AnnouncementFailed {
                id: 1,
                source_object:
                    ErrorEspeak::State {
                        operation: "sintetizar_tecla",
                        current_status: ENCODING_UNKNOWN,
                    },
            }) => return Ok(()),
            Err(error) => return Err(error.into()),
            Ok(audio_chunk) => {
                check_samples(&samples[..audio_chunk.samples])?;
                if audio_chunk.completed_record {
                    return Err(io::Error::other("deletreo_fallo.fin_sin_aviso").into());
                }
                pause_if_empty(audio_chunk.samples);
            }
        }
    }
}

fn consume_recovery(voice: &mut Espeak) -> Outcome<usize> {
    let upper_bound = Instant::now() + Duration::from_secs(30);
    let mut samples = [0.0; 257];
    let mut total = 0;
    let mut no_zero = false;
    loop {
        check_timeout(upper_bound)?;
        // a repeated notice of the previous id or any other error rejects the probe.
        let audio_chunk = voice.synthesize(&mut samples)?;
        no_zero |= check_samples(&samples[..audio_chunk.samples])?;
        total += audio_chunk.samples;
        if audio_chunk.completed_record {
            if total == 0 || !no_zero {
                return Err(io::Error::other("deletreo_fallo.recuperacion_sin_pcm").into());
            }
            return Ok(total);
        }
        pause_if_empty(audio_chunk.samples);
    }
}

fn check_without_duplicates(voice: &mut Espeak) -> Outcome<()> {
    for _ in 0..8 {
        let audio_chunk = voice.synthesize(&mut [0.0; 257])?;
        if audio_chunk.samples != 0 || !audio_chunk.completed_record {
            return Err(io::Error::other("deletreo_fallo.salida_tardia").into());
        }
    }
    Ok(())
}

fn check_samples(samples: &[f32]) -> Outcome<bool> {
    if samples
        .iter()
        .any(|demonstration| !demonstration.is_finite() || !(-1.0..=1.0).contains(demonstration))
    {
        return Err(io::Error::other("deletreo_fallo.pcm_invalido").into());
    }
    Ok(samples
        .iter()
        .any(|demonstration| demonstration.abs() > 0.0))
}

fn check_timeout(upper_bound: Instant) -> Outcome<()> {
    if Instant::now() >= upper_bound {
        return Err(io::Error::other("deletreo_fallo.plazo").into());
    }
    Ok(())
}

fn pause_if_empty(samples: usize) {
    if samples == 0 {
        std::thread::park_timeout(Duration::from_millis(1));
    }
}

fn indicator(spoken_text: &str) -> Outcome<()> {
    println!("{spoken_text}");
    io::stdout().flush()?;
    Ok(())
}
