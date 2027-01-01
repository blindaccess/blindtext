//! Native tests of Mateo. `BLINDTEXT_RHVOICE_DATOS` names its data folder. They only run when asked:
//! `cargo test -p infrastructure_speech --features voices_by_hand --test rhvoice_real`.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use application_layer::SpeechEngine;
use domain::{Priority, SpeechRate};
use infrastructure_speech::{ConfigurationEspeak, EngineReader, Rhvoice, RhvoiceVoice};

#[test]
fn mateo_publishes_pcm_and_discards_old_speech_on_cutoff() {
    let project_data = data_folder();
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
    let project_data = data_folder();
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

// The data of the voice, which has to be there when these tests are asked for.
fn data_folder() -> PathBuf {
    let folder = std::env::var_os("BLINDTEXT_RHVOICE_DATOS");
    assert!(
        folder.is_some(),
        "BLINDTEXT_RHVOICE_DATOS has to name the data of Mateo"
    );
    folder.unwrap().into()
}

fn mateo(project_data: &Path, rate: SpeechRate) -> EngineReader {
    let blocks = ConfigurationEspeak::default();
    let voice = RhvoiceVoice {
        data: Some(project_data.to_owned()),
        // without a name another voice could take his place
        name: Some("Mateo".to_owned()),
        ..RhvoiceVoice::default()
    };
    let engine = EngineReader::Rhvoice(Rhvoice::make(voice, rate, blocks).unwrap());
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
