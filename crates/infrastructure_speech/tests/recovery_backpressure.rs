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

#[test]
fn worker_survives_full_pcm_ring_and_accepts_new_phrase() {
    let preparation = PreparationEspeak::new_instance().unwrap();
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

    // Drain until the end of the invalidated phrase; admit a single transient notification from the
    // discarded announcement while the worker publishes its state.
    let limit_draining = Instant::now() + Duration::from_secs(3);
    let mut samples = [0.0_f32; 257];
    let mut notice_temporary = false;
    loop {
        assert!(
            Instant::now() < limit_draining,
            "no termino el drenaje tras el corte"
        );
        match engine.synthesize(&mut samples) {
            Ok(audio_chunk) => {
                assert_eq!(
                    audio_chunk.samples, 0,
                    "se devolvio pcm de la frase cortada"
                );
                if audio_chunk.completed_record {
                    break;
                }
            }
            Err(ErrorEngineSpeech::AnnouncementDiscarded { id: 1 }) if !notice_temporary => {
                notice_temporary = true;
            }
            Err(error) => panic!("error terminal o aviso repetido al drenar: {error}"),
        }
        thread::park_timeout(Duration::from_millis(1));
    }

    engine.launch("voz recuperada", Priority::Enqueue).unwrap();
    let limit_new = Instant::now() + Duration::from_secs(5);
    let mut total = 0;
    let mut no_null = false;
    loop {
        assert!(
            Instant::now() < limit_new,
            "la nueva frase no termino a tiempo"
        );
        match engine.synthesize(&mut samples) {
            Ok(audio_chunk) => {
                total += audio_chunk.samples;
                no_null |= samples[..audio_chunk.samples]
                    .iter()
                    .any(|demonstration| *demonstration != 0.0);
                if audio_chunk.completed_record {
                    assert!(total > 0, "la nueva frase termino sin pcm");
                    assert!(no_null, "el pcm de la nueva frase fue todo cero");
                    break;
                }
            }
            Err(ErrorEngineSpeech::AnnouncementDiscarded { id: 1 }) if !notice_temporary => {
                notice_temporary = true;
            }
            Err(error) => panic!("el trabajador no se recupero: {error}"),
        }
        thread::park_timeout(Duration::from_millis(1));
    }
    // a busy computer may tell it with the new phrase
    assert!(
        notice_temporary,
        "no se comprobo el descarte por contrapresion"
    );
}
