//! Integration with real eSpeak; a single global FFI cycle per process.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use application_layer::SpeechEngine;
use domain::{AlphabetPhonetic, NamePhonetic, Priority, SpellingMode};
use ffi_espeak::PreparationEspeak;
use infrastructure_speech::{ConfigurationEspeak, ErrorEngineSpeech, Espeak, start_spelling};

const NAMES: &[NamePhonetic] = &[
    NamePhonetic {
        letter: 'a',
        object_name: "alfa",
    },
    NamePhonetic {
        letter: 'b',
        object_name: "bravo",
    },
];

#[test]
fn real_spelling_and_recovery() {
    let preparation = PreparationEspeak::new_instance().unwrap();
    let configuration = ConfigurationEspeak {
        orders: 1,
        blocks_pcm: 1,
        timeout_without_consumer: Duration::from_secs(30),
        ..ConfigurationEspeak::default()
    };
    let mut engine = Espeak::make(preparation, configuration).unwrap();
    ordinary_and_empty(&mut engine);
    phonetic_and_crossing_of_blocks(&mut engine);
    validation_no_short(&mut engine);
    cutoff_and_queue(&mut engine);
    priorities(&mut engine);
}

fn launch(engine: &mut Espeak, spoken_text: &str, precedence: Priority) {
    start_spelling(engine, spoken_text, precedence, SpellingMode::Ordinary).unwrap();
}

fn ordinary_and_empty(engine: &mut Espeak) {
    launch(engine, "aÑá ,\u{301}", Priority::Enqueue);
    assert!(consume(engine) > 0);
    launch(engine, "", Priority::Enqueue);
    assert_eq!(consume(engine), 0);
    engine.launch("texto posterior", Priority::Enqueue).unwrap();
    assert!(consume(engine) > 0);
}

fn phonetic_and_crossing_of_blocks(engine: &mut Espeak) {
    let alphabet = AlphabetPhonetic::new_item(NAMES).unwrap();
    start_spelling(
        engine,
        "abab",
        Priority::Enqueue,
        SpellingMode::Phonetic(alphabet),
    )
    .unwrap();
    assert!(consume(engine) > 0);
    launch(engine, &"a".repeat(32), Priority::Enqueue);
    assert!(consume(engine) > 0);
    // Once the order has finished, no samples should remain after it.
    for _ in 0..3 {
        let audio_chunk = engine.synthesize(&mut [0.0; 137]).unwrap();
        assert_eq!(audio_chunk.samples, 0);
        assert!(audio_chunk.completed_record);
    }
}

fn validation_no_short(engine: &mut Espeak) {
    launch(engine, &"a".repeat(32), Priority::Enqueue);
    wait_first_pcm(engine);
    assert!(matches!(
        start_spelling(engine, "x\0y", Priority::Interrupt, SpellingMode::Ordinary),
        Err(ErrorEngineSpeech::TextWithNul)
    ));
    assert!(matches!(
        start_spelling(
            engine,
            &"x".repeat(4097),
            Priority::Interrupt,
            SpellingMode::Ordinary
        ),
        Err(ErrorEngineSpeech::TextLong)
    ));
    assert!(consume(engine) > 0);
}

fn cutoff_and_queue(engine: &mut Espeak) {
    launch(engine, &"a".repeat(128), Priority::Enqueue);
    wait_first_pcm(engine);
    // The consumer stops, and the full request must fit in a single slot.
    launch(engine, &"a".repeat(4096), Priority::Enqueue);
    engine.control().cut_off().unwrap();
    wait_cutoff(engine);
    start_after_cutoff(engine);
    assert!(consume(engine) > 0);
}

fn start_after_cutoff(engine: &mut Espeak) {
    let upper_bound = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(
            Instant::now() < upper_bound,
            "la cola no se libero despues del corte"
        );
        match engine.launch("despues del corte", Priority::Removal) {
            Ok(()) => return,
            Err(ErrorEngineSpeech::QueueFull) => {
                std::thread::park_timeout(Duration::from_millis(1));
            }
            Err(error) => panic!("fallo inesperado al iniciar despues del corte: {error}"),
        }
    }
}

fn priorities(engine: &mut Espeak) {
    // the same letters always take the same samples, so the total tells which ones sounded
    launch(engine, "b", Priority::Enqueue);
    let letter = consume(engine);
    launch(engine, &"a".repeat(32), Priority::Enqueue);
    wait_first_pcm(engine);
    let series = consume(engine);
    assert!(letter > 0 && series > letter * 4);
    launch(engine, &"a".repeat(32), Priority::Enqueue);
    wait_first_pcm(engine);
    launch(engine, "b", Priority::Interrupt);
    let interrupted = consume(engine);
    assert!(interrupted >= letter / 2 && interrupted < letter * 2);
    launch(engine, &"a".repeat(32), Priority::Enqueue);
    wait_first_pcm(engine);
    launch(engine, "b", Priority::Replace);
    let replaced = consume(engine);
    assert!(
        replaced >= series + letter / 2,
        "{replaced} {series} {letter}"
    );
    engine.launch("voz posterior", Priority::Enqueue).unwrap();
    assert!(consume(engine) > 0);
}

fn wait_first_pcm(engine: &mut Espeak) {
    let upper_bound = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(Instant::now() < upper_bound, "no llego el primer PCM");
        let audio_chunk = engine.synthesize(&mut [0.0; 17]).unwrap();
        assert!(
            !audio_chunk.completed_record,
            "la orden termino antes del corte"
        );
        if audio_chunk.samples > 0 {
            return;
        }
        std::thread::park_timeout(Duration::from_millis(1));
    }
}

fn wait_cutoff(engine: &mut Espeak) {
    let upper_bound = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(Instant::now() < upper_bound, "no termino el corte");
        let audio_chunk = engine.synthesize(&mut [0.0; 137]).unwrap();
        assert_eq!(audio_chunk.samples, 0, "reaparecio PCM anterior al corte");
        if audio_chunk.completed_record {
            return;
        }
        std::thread::park_timeout(Duration::from_millis(1));
    }
}

fn consume(engine: &mut Espeak) -> usize {
    let upper_bound = Instant::now() + Duration::from_secs(30);
    let mut samples = [0.0; 137];
    let mut total = 0;
    loop {
        assert!(Instant::now() < upper_bound, "no llego el fin de la orden");
        let audio_chunk = engine.synthesize(&mut samples).unwrap();
        assert!(audio_chunk.samples <= samples.len());
        for demonstration in &samples[..audio_chunk.samples] {
            assert!(demonstration.is_finite() && (-1.0..=1.0).contains(demonstration));
        }
        total += audio_chunk.samples;
        if audio_chunk.completed_record {
            return total;
        }
        if audio_chunk.samples == 0 {
            std::thread::park_timeout(Duration::from_millis(1));
        }
    }
}
