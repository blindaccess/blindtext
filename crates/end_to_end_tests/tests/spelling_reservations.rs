//! Counts only the calling thread; the C library and its worker are left out.
#![cfg(target_os = "linux")]
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]
use application_layer::SpeechEngine;
use domain::{AlphabetPhonetic, Priority, SpellingMode};
use ffi_espeak::PreparationEspeak;
use ffi_linux::{AllocatorCounter, count_reservations};
use infrastructure_speech::{ConfigurationEspeak, ErrorEngineSpeech, Espeak, start_spelling};
use messages::ALPHABET_PHONETIC_OACI;
use std::hint::black_box;
use std::time::{Duration, Instant};

#[global_allocator]
static ALLOCATOR: AllocatorCounter = AllocatorCounter;

#[test]
fn admission_cutoff_and_spelling_consumption_do_not_reserve_in_caller() {
    let preparation = PreparationEspeak::new_instance().unwrap();
    let mut voice = Espeak::make(preparation, ConfigurationEspeak::default()).unwrap();
    let alphabet = AlphabetPhonetic::new_item(&ALPHABET_PHONETIC_OACI).unwrap();
    let (_, positive) = count_reservations(|| black_box(vec![0_u8; 4096]));
    assert!(positive > 0);
    for operation_mode in [SpellingMode::Ordinary, SpellingMode::Phonetic(alphabet)] {
        let (outcome, reservations) = count_reservations(|| {
            start_spelling(&mut voice, "aÑá ,jX", Priority::Enqueue, operation_mode)
        });
        outcome.unwrap();
        assert_eq!(reservations, 0, "la admisión reservó memoria Rust");
        consume_measured(&mut voice);
        rejections_no_reserve(&mut voice, operation_mode);
    }
    cutoff_measured(&mut voice);
}

fn rejections_no_reserve(voice: &mut Espeak, operation_mode: SpellingMode) {
    let length = "a".repeat(4097);
    for (spoken_text, class_kind) in [("a\0b", 0), (length.as_str(), 1)] {
        let (outcome, reservations) = count_reservations(|| {
            start_spelling(voice, spoken_text, Priority::Interrupt, operation_mode)
        });
        assert_eq!(reservations, 0);
        match class_kind {
            0 => assert!(matches!(outcome, Err(ErrorEngineSpeech::TextWithNul))),
            _ => assert!(matches!(outcome, Err(ErrorEngineSpeech::TextLong))),
        }
    }
}

fn cutoff_measured(voice: &mut Espeak) {
    let length = "a".repeat(4096);
    let control = voice.control();
    let (outcome, reservations) = count_reservations(|| {
        start_spelling(voice, &length, Priority::Enqueue, SpellingMode::Ordinary)
    });
    outcome.unwrap();
    assert_eq!(reservations, 0);
    let (outcome, reservations) = count_reservations(|| control.cut_off());
    outcome.unwrap();
    assert_eq!(reservations, 0);
    let upper_bound = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(Instant::now() < upper_bound, "no terminó el corte");
        let mut samples = [0.0; 128];
        let (outcome, reservations) = count_reservations(|| voice.synthesize(&mut samples));
        let audio_chunk = outcome.unwrap();
        assert_eq!(reservations, 0);
        assert_eq!(audio_chunk.samples, 0);
        if audio_chunk.completed_record {
            break;
        }
        std::thread::park_timeout(Duration::from_millis(1));
    }
    start_spelling(voice, "z", Priority::Removal, SpellingMode::Ordinary).unwrap();
    consume_measured(voice);
}

fn consume_measured(voice: &mut Espeak) {
    let upper_bound = Instant::now() + Duration::from_secs(30);
    let mut total = 0;
    let mut no_zero = false;
    loop {
        assert!(Instant::now() < upper_bound, "no terminó el deletreo");
        let mut samples = [0.0; 257];
        let (outcome, reservations) = count_reservations(|| voice.synthesize(&mut samples));
        let audio_chunk = outcome.unwrap();
        assert_eq!(reservations, 0, "la lectura reservó memoria Rust");
        assert!(samples[..audio_chunk.samples].iter().all(|m| m.is_finite()));
        no_zero |= samples[..audio_chunk.samples].iter().any(|m| *m != 0.0);
        total += audio_chunk.samples;
        if audio_chunk.completed_record {
            break;
        }
        std::thread::park_timeout(Duration::from_millis(1));
    }
    assert!(total > 0 && no_zero);
}
