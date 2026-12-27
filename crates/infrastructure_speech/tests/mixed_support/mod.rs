//! Models and PCM records shared by the tests of the mixed voice.
//!
//! eSpeak starts once per process, so each test lives in its own file.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use application_layer::SpeechEngine;
use domain::Priority;
use infrastructure_speech::engine_reader::take_start_order;
use infrastructure_speech::{EngineReader, ErrorEngineSpeech, ModelsDaniela};

pub const FAST: &str = "Texto de seguimiento.";
pub const READING: &str = "Hola, ¿cómo estás? El correo y los documentos ya están listos.";

/// Daniela's models, or nothing in a computer without them. What a variable names has to be there.
pub fn models() -> Option<ModelsDaniela> {
    let given = |variable| std::env::var_os(variable).map(PathBuf::from);
    // Without a home there are no usual places, but what was asked for has to be there all the same.
    let house = given("HOME").unwrap_or_else(|| PathBuf::from("/nonexistent"));
    choose_models(&house, given("BLINDTEXT_ORT"), given("BLINDTEXT_VOZ"))
}

/// The models of the usual places, except for the ones that were given.
pub fn choose_models(
    house: &Path,
    library: Option<PathBuf>,
    voice: Option<PathBuf>,
) -> Option<ModelsDaniela> {
    let is_explicit = library.is_some() || voice.is_some();
    let library = library.unwrap_or_else(|| house.join("ort-1.31.1/libonnxruntime.so.1.31.1"));
    let voice =
        voice.unwrap_or_else(|| house.join(".local/share/blindtext/voces/es_AR-daniela-high"));
    let models = models_of(library, &voice, "es_AR-daniela-high");
    assert!(
        models.is_some() || !is_explicit,
        "the requested models are missing"
    );
    models
}

/// The models of a voice folder, if every file is there.
pub fn models_of(library: PathBuf, voice: &Path, name: &str) -> Option<ModelsDaniela> {
    let models = ModelsDaniela {
        library,
        json: voice.join(format!("{name}.onnx.json")),
        serializer: voice.join(format!("transmision/{name}.encoder.onnx")),
        message_decoder: voice.join(format!("transmision/{name}.decoder.onnx")),
        threads: 2,
        tone: domain::DanielaPitch::default(),
        speed: domain::DanielaSpeed::default(),
        duration: domain::DanielaDuration::default(),
        accelerator: None,
    };
    let available_items = [
        &models.library,
        &models.json,
        &models.serializer,
        &models.message_decoder,
    ]
    .into_iter()
    .all(|file_path| file_path.is_file());
    available_items.then_some(models)
}

#[derive(Default)]
pub struct Record {
    pub beginnings: Vec<u64>,
    pub failures: Vec<u64>,
    pub pcm: BTreeMap<u64, Vec<u32>>,
}

pub fn register_entry(
    engine: &mut EngineReader,
    registration: &mut Record,
    upper_bound: Instant,
    stop_in_start: bool,
) {
    let mut destination = [0.0_f32; 512];
    loop {
        assert!(Instant::now() < upper_bound, "se agotó la espera de PCM");
        match engine.synthesize_per_order(&mut destination) {
            Ok(audio_chunk) => {
                if let Some(id) = take_start_order(engine) {
                    registration.beginnings.push(id);
                }
                if audio_chunk.completed_record {
                    assert!(engine.without_activity(), "terminó con órdenes pendientes");
                }
                if audio_chunk.samples == 0 {
                    if engine.without_activity() {
                        break;
                    }
                    thread::park_timeout(upper_bound.saturating_duration_since(Instant::now()));
                    continue;
                }
                assert!(
                    destination[..audio_chunk.samples]
                        .iter()
                        .all(|pcm| pcm.is_finite())
                );
                let id = *registration.beginnings.last().unwrap();
                registration.pcm.entry(id).or_default().extend(
                    destination[..audio_chunk.samples]
                        .iter()
                        .map(|pcm| pcm.to_bits()),
                );
                if stop_in_start {
                    break;
                }
            }
            Err(
                ErrorEngineSpeech::AnnouncementIpa { id, .. }
                | ErrorEngineSpeech::AnnouncementPiper { id, .. },
            ) => {
                registration.failures.push(id);
            }
            Err(error) => panic!("fallo inesperado: {error:?}"),
        }
    }
}

pub fn drain_contents(engine: &mut EngineReader, stop_in_start: bool) -> Record {
    let mut registration = Record::default();
    register_entry(
        engine,
        &mut registration,
        Instant::now() + Duration::from_secs(25),
        stop_in_start,
    );
    registration
}

pub fn enqueue_fast(engine: &mut EngineReader) {
    engine.launch(FAST, Priority::Enqueue).unwrap();
}
