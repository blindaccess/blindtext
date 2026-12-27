//! Per-thread counter: names, unknown groups and writer errors.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]
use ffi_linux::{AllocatorCounter, count_reservations};
use messages::{NormalizationOptions, name_emoji, normalize};
use std::fmt;
use std::hint::black_box;
use std::io::{Cursor, Write};

#[global_allocator]
static ALLOCATOR: AllocatorCounter = AllocatorCounter;

const CASES: &[(&str, &str)] = &[
    ("hola😀mundo", "hola cara sonriendo mundo"),
    ("🇦🇷", "Bandera: Argentina"),
    ("1️⃣", "tecla: 1"),
    ("1.2😀", "1.2 cara sonriendo"),
    ("1😀 casa", "uno cara sonriendo casa"),
    ("❤️", "corazón rojo"),
    ("❤\u{fe0e}", "❤\u{fe0e}"),
    (
        "👩🏽‍💻",
        "profesional de la tecnología mujer: tono de piel medio",
    ),
    ("👩\u{200d}🇦🇷", "👩\u{200d}🇦🇷"),
    ("x\u{200d}😀", "x\u{200d}😀"),
    ("😀\u{200d}\u{301}🇦🇷", "😀\u{200d}\u{301}🇦🇷"),
    ("\u{600}\u{301}😀", "\u{600}\u{301}😀"),
];

#[test]
fn names_and_normalization_do_not_allocate_on_tested_paths() {
    let (_, control) = count_reservations(|| black_box(vec![0_u8; 1024]));
    assert!(control > 0);
    let mut output_result = String::with_capacity(2048);
    let (correct, reservations) = count_reservations(|| {
        let mut correct = true;
        for (input_entry, anticipated) in CASES {
            output_result.clear();
            correct &= normalize(
                input_entry,
                NormalizationOptions::default(),
                &mut output_result,
            )
            .is_ok();
            correct &= output_result == *anticipated;
        }
        correct &= name_emoji(black_box("😀")) == Some("cara sonriendo");
        correct &= name_emoji(black_box("❤\u{fe0e}")).is_none();
        correct
    });
    assert!(correct, "la lectura o conservación no coincide");
    assert_eq!(reservations, 0);
}

#[test]
fn long_unknown_sequences_are_not_cut_to_catalog_limit() {
    let input_entry = format!("{}🇦🇷", "👩\u{200d}".repeat(300));
    let mut output_result = String::with_capacity(input_entry.len() + 512);
    let (outcome, reservations) = count_reservations(|| {
        normalize(
            &input_entry,
            NormalizationOptions::default(),
            &mut output_result,
        )
    });
    outcome.unwrap();
    assert_eq!(output_result, input_entry);
    assert_eq!(reservations, 0);
}

#[test]
fn repeated_full_sequences_preserve_existing_format() {
    for (input_entry, anticipated, threshold) in [
        ("😀😀😀", "cara sonriendo repetido tres veces", 3),
        ("🇦🇷🇦🇷", "Bandera: Argentina repetido dos veces", 2),
        ("😀😀", "cara sonriendo cara sonriendo", 1),
    ] {
        let mut output_result = String::with_capacity(2048);
        let options = NormalizationOptions {
            threshold_repetition: threshold,
            ..NormalizationOptions::default()
        };
        let (outcome, reservations) =
            count_reservations(|| normalize(input_entry, options, &mut output_result));
        outcome.unwrap();
        assert_eq!(output_result, anticipated);
        assert_eq!(reservations, 0);
    }
}

struct DestinationBounded<'a>(Cursor<&'a mut [u8]>);

impl fmt::Write for DestinationBounded<'_> {
    fn write_str(&mut self, spoken_text: &str) -> fmt::Result {
        self.0
            .write_all(spoken_text.as_bytes())
            .map_err(|_| fmt::Error)
    }
}

#[test]
fn writer_error_propagates_without_reserving_even_with_prefix_remaining() {
    let mut space = [0; 4];
    let mut destination = DestinationBounded(Cursor::new(space.as_mut_slice()));
    let (outcome, reservations) =
        count_reservations(|| normalize("😀", NormalizationOptions::default(), &mut destination));
    assert_eq!(outcome, Err(fmt::Error));
    assert_eq!(reservations, 0);
    assert_eq!(space, *b"cara");
}

#[test]
fn unregistered_candidates_stay_literal_during_active_repeat() {
    for (input_entry, anticipated) in [
        ("😀🏻🏻🏻😀", "😀🏻🏻🏻 cara sonriendo"),
        ("🇦🇦🇦🇦😀", "🇦🇦🇦🇦 cara sonriendo"),
        ("👩\u{200d}🇦🇷😀", "👩\u{200d}🇦🇷 cara sonriendo"),
        (
            "😀\u{200d}\u{301}🇦🇷😀",
            "😀\u{200d}\u{301}🇦🇷 cara sonriendo",
        ),
    ] {
        let mut output_result = String::with_capacity(2048);
        let options = NormalizationOptions {
            threshold_repetition: 3,
            ..NormalizationOptions::default()
        };
        let (outcome, reservations) =
            count_reservations(|| normalize(input_entry, options, &mut output_result));
        outcome.unwrap();
        assert_eq!(output_result, anticipated);
        assert_eq!(reservations, 0);
    }
}
