//! Regression test of the worker's recovery after PCM ring backpressure.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use std::thread;
use std::time::{Duration, Instant};

use application_layer::SpeechEngine;
use domain::Priority;
use ffi_espeak::PreparationEspeak;
use infrastructure_speech::{ConfigurationEspeak, ErrorEngineSpeech, Espeak};

// Wait, without reading audio, until the worker drops the first phrase.
fn wait_for_drop(engine: &Espeak) {
    let limit = Instant::now() + Duration::from_secs(60);
    while !engine.dropped_announcement(1) {
        assert!(Instant::now() < limit, "the phrase was never dropped");
        thread::sleep(Duration::from_millis(5));
    }
}

// Read until the end of the phrase: how many samples, and whether any of them sounds. The discard of
// the first phrase may be told once.
fn read_phrase(engine: &mut Espeak, discard_told: &mut bool, time: Duration) -> (usize, bool) {
    let limit = Instant::now() + time;
    let mut samples = [0.0_f32; 257];
    let mut total = 0;
    let mut no_null = false;
    loop {
        assert!(Instant::now() < limit, "la frase no termino a tiempo");
        match engine.synthesize(&mut samples) {
            Ok(chunk) => {
                total += chunk.samples;
                no_null |= samples[..chunk.samples].iter().any(|sample| *sample != 0.0);
                if chunk.completed_record {
                    return (total, no_null);
                }
            }
            Err(ErrorEngineSpeech::AnnouncementDiscarded { id: 1 }) if !*discard_told => {
                *discard_told = true;
            }
            Err(error) => panic!("error terminal o aviso repetido: {error}"),
        }
        thread::park_timeout(Duration::from_millis(1));
    }
}

#[test]
fn worker_survives_full_pcm_ring_and_accepts_new_phrase() {
    let preparation = PreparationEspeak::new().unwrap();
    let deadline = Duration::from_secs(2);
    let mut engine = Espeak::make(
        preparation,
        ConfigurationEspeak {
            blocks_pcm: 1,
            timeout_without_consumer: deadline,
            ..ConfigurationEspeak::default()
        },
    )
    .unwrap();
    let control = engine.control();

    // Do not read during the deadline: the long phrase forces the producer to fill the ring.
    let phrase_long = "contrapresion de audio. ".repeat(80);
    engine.launch(&phrase_long, Priority::Enqueue).unwrap();
    wait_for_drop(&engine);

    // It must still be possible to order a cut from the control thread.
    control.cut_off().unwrap();

    // Drain until the end of the invalidated phrase; the worker may still tell its discard.
    let mut discard_told = false;
    let cut = read_phrase(&mut engine, &mut discard_told, Duration::from_secs(3));
    assert_eq!(cut, (0, false), "se devolvio pcm de la frase cortada");

    engine.launch("voz recuperada", Priority::Enqueue).unwrap();
    let (total, no_null) = read_phrase(&mut engine, &mut discard_told, Duration::from_secs(5));
    assert!(total > 0, "la nueva frase termino sin pcm");
    assert!(no_null, "el pcm de la nueva frase fue todo cero");
    // a busy computer may tell it with the new phrase
    assert!(discard_told, "no se comprobo el descarte por contrapresion");
}
