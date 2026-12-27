//! Optional native test with the Mateo data directory indicated by the environment.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use application_layer::SpeechEngine;
use domain::{Priority, SpeechRate};
use infrastructure_speech::{ConfigurationEspeak, EngineReader, Rhvoice};

#[test]
fn mateo_publishes_pcm_and_discards_old_speech_on_cutoff() {
    let Some(project_data) = std::env::var_os("BLINDTEXT_RHVOICE_DATOS").map(PathBuf::from) else {
        return;
    };
    let mut engine = mateo(&project_data, SpeechRate::default());
    assert!(engine.frequency() > 0);

    engine
        .launch("Hola, ¿cómo estás?", Priority::Enqueue)
        .unwrap();
    assert!(collect_until(&mut engine, false));

    engine
        .launch(
            "Esta frase se interrumpe al llegar el primer bloque de voz.",
            Priority::Enqueue,
        )
        .unwrap();
    assert!(collect_until(&mut engine, true));
    engine.control().cut_off().unwrap();
    assert!(!collect_until(&mut engine, false));

    engine
        .launch("La voz sigue activa.", Priority::Enqueue)
        .unwrap();
    assert!(collect_until(&mut engine, false));
}

// The same phrase takes about half the time when the reader asks for twice the speed.
#[test]
fn mateo_speaks_at_the_speed_of_the_reader() {
    let Some(project_data) = std::env::var_os("BLINDTEXT_RHVOICE_DATOS").map(PathBuf::from) else {
        return;
    };
    let samples = [175, 350].map(|speed| {
        let mut engine = mateo(&project_data, SpeechRate::new(speed).unwrap());
        engine
            .launch("Guardar como, botón, tres de cinco.", Priority::Enqueue)
            .unwrap();
        count_samples(&mut engine)
    });
    assert!(samples[1] * 10 < samples[0] * 7, "{samples:?}");
    assert!(samples[1] * 10 > samples[0] * 3, "{samples:?}");
}

fn mateo(project_data: &Path, rate: SpeechRate) -> EngineReader {
    let blocks = ConfigurationEspeak::default();
    let engine = EngineReader::Rhvoice(Rhvoice::make(Some(project_data), rate, blocks).unwrap());
    engine.register_consumer(thread::current()).unwrap();
    engine
}

fn count_samples(engine: &mut EngineReader) -> usize {
    let upper_bound = Instant::now() + Duration::from_secs(5);
    let mut pcm = [0.0; 128];
    let mut samples = 0;
    loop {
        assert!(Instant::now() < upper_bound, "Mateo dejó de entregar PCM");
        let audio_chunk = engine.synthesize_per_order(&mut pcm).unwrap();
        samples += audio_chunk.samples;
        if audio_chunk.completed_record {
            return samples;
        }
        if audio_chunk.samples == 0 {
            thread::park_timeout(Duration::from_millis(10));
        }
    }
}

fn collect_until(engine: &mut EngineReader, first_element: bool) -> bool {
    let upper_bound = Instant::now() + Duration::from_secs(5);
    let mut pcm = [0.0; 128];
    let mut audible = false;
    loop {
        assert!(Instant::now() < upper_bound, "Mateo dejó de entregar PCM");
        let audio_chunk = engine.synthesize_per_order(&mut pcm).unwrap();
        audible |= pcm[..audio_chunk.samples]
            .iter()
            .any(|&demonstration| demonstration != 0.0);
        if audio_chunk.completed_record || (first_element && audible) {
            return audible;
        }
        if audio_chunk.samples == 0 {
            thread::park_timeout(Duration::from_millis(10));
        }
    }
}
