//! Per-thread reserve of the normalizer with explicit quantities and symbols.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

use ffi_linux::{AllocatorCounter, count_reservations};
use messages::{NormalizationOptions, normalize};
use std::fmt;
use std::hint::black_box;
use std::io::{Cursor, Write};

#[global_allocator]
static ALLOCATOR: AllocatorCounter = AllocatorCounter;

#[test]
fn quantities_and_rejections_do_not_reserve_prepared_destination() {
    let (_, control) = count_reservations(|| black_box(vec![0_u8; 1024]));
    assert!(control > 0);
    let cases = [
        (
            "1kg 21km 101g",
            "un kilogramo veintiún kilómetros ciento un gramos",
        ),
        (
            "0m -1cm +2mm",
            "cero metros menos un centímetro más dos milímetros",
        ),
        ("1000000kg", "un millón de kilogramos"),
        ("1Kg 1.5m 01mm", "1Kg 1.5m 01mm"),
        ("1kg😀", "un kilogramo cara sonriendo"),
        (
            "1 kg 21\u{a0}km 2\u{202f}g",
            "un kilogramo veintiún\u{a0}kilómetros dos\u{202f}gramos",
        ),
        ("1000000\u{202f}m", "un millón de\u{202f}metros"),
        ("01 kg 1\tmm", "cero uno kg uno\tmm"),
        ("1,50kg", "uno coma cinco cero kilogramos"),
        ("-1,00\u{a0}m", "menos uno coma cero cero\u{a0}metro"),
        ("+0,00 mm", "más cero coma cero cero milímetros"),
        (
            "21,01\u{202f}km",
            "veintiuno coma cero uno\u{202f}kilómetros",
        ),
        ("1000000,5g", "un millón coma cinco gramos"),
        ("1,5kg😀", "uno coma cinco kilogramos cara sonriendo"),
        ("1,,5kg 1,5,0 kg 01,5m", "1,,5kg 1,5,0 kg 01,5m"),
        ("1,5\tkg 1.5 m", "1,5\tkg 1.5 m"),
    ];
    let mut output_result = String::with_capacity(1024);
    let (correct, reservations) = count_reservations(|| {
        let mut correct = true;
        for (input_entry, anticipated) in cases {
            output_result.clear();
            correct &= normalize(
                input_entry,
                NormalizationOptions::default(),
                &mut output_result,
            )
            .is_ok();
            correct &= output_result == anticipated;
        }
        correct
    });
    assert!(correct, "la salida del normalizador no coincide");
    assert_eq!(reservations, 0);
}

struct DestinationPartial<'a>(Cursor<&'a mut [u8]>);

impl fmt::Write for DestinationPartial<'_> {
    fn write_str(&mut self, spoken_text: &str) -> fmt::Result {
        self.0
            .write_all(spoken_text.as_bytes())
            .map_err(|_| fmt::Error)
    }
}

#[test]
fn failure_with_partial_prefix_propagates_without_reserving() {
    for input_entry in [
        "1000000kg",
        "1000000\u{202f}kg",
        "21  km",
        "1,50kg",
        "-0,00\u{a0}g",
        "1000000,5 kg",
        "(21,01\u{202f}km).",
    ] {
        let mut space = [0; 4];
        let mut destination = DestinationPartial(Cursor::new(space.as_mut_slice()));
        let (outcome, reservations) = count_reservations(|| {
            normalize(
                input_entry,
                NormalizationOptions::default(),
                &mut destination,
            )
        });
        assert_eq!(outcome, Err(fmt::Error));
        assert_eq!(reservations, 0);
        assert!(space.iter().any(|byte| *byte != 0));
    }
}

struct DestinationFragment {
    piece: &'static str,
    failures: usize,
    writes_subsequent: usize,
}

impl fmt::Write for DestinationFragment {
    fn write_str(&mut self, spoken_text: &str) -> fmt::Result {
        if self.failures > 0 {
            self.writes_subsequent += 1;
            return Err(fmt::Error);
        }
        if spoken_text == self.piece {
            self.failures += 1;
            return Err(fmt::Error);
        }
        Ok(())
    }
}

#[test]
fn separator_and_punctuation_propagate_first_error() {
    for (input_entry, piece) in [
        ("21\u{202f}km", "\u{202f}"),
        ("1 kg…", "…"),
        ("21,01\u{202f}km", "\u{202f}"),
        ("1,5 kg…", "…"),
    ] {
        let mut destination = DestinationFragment {
            piece,
            failures: 0,
            writes_subsequent: 0,
        };
        let (outcome, reservations) = count_reservations(|| {
            normalize(
                input_entry,
                NormalizationOptions::default(),
                &mut destination,
            )
        });
        assert_eq!(outcome, Err(fmt::Error));
        assert_eq!(reservations, 0);
        assert_eq!(destination.failures, 1);
        assert_eq!(destination.writes_subsequent, 0);
    }
}

struct DestinationCount {
    calls: usize,
    fail_in: usize,
}

impl fmt::Write for DestinationCount {
    fn write_str(&mut self, _: &str) -> fmt::Result {
        self.calls += 1;
        if self.calls == self.fail_in {
            Err(fmt::Error)
        } else {
            Ok(())
        }
    }
}

#[test]
fn decimal_errors_propagate_without_retry_or_reservation() {
    for input_entry in [
        "-0,00kg",
        "(1,50 kg).",
        "21,01\u{202f}km",
        "1,5kg😀",
        "1,,5kg",
        "1m²",
        "21 m³",
        "1,50m/s",
        "(1,00\u{202f}km/h).",
        "1m²😀",
        "1m/s😀",
        "1m^2",
    ] {
        let mut complete_item = DestinationCount {
            calls: 0,
            fail_in: 0,
        };
        normalize(
            input_entry,
            NormalizationOptions::default(),
            &mut complete_item,
        )
        .unwrap();
        assert!(complete_item.calls > 0);
        for fail_in in 1..=complete_item.calls {
            let mut destination = DestinationCount { calls: 0, fail_in };
            let (outcome, reservations) = count_reservations(|| {
                normalize(
                    input_entry,
                    NormalizationOptions::default(),
                    &mut destination,
                )
            });
            assert_eq!(outcome, Err(fmt::Error));
            assert_eq!(destination.calls, fail_in);
            assert_eq!(reservations, 0);
        }
    }
}

#[test]
fn compound_units_do_not_reserve_with_prepared_destination() {
    let (_, control) = count_reservations(|| black_box(vec![0_u8; 1024]));
    assert!(control > 0);
    let cases = [
        ("1m²", "un metro cuadrado"),
        ("21 m³", "veintiún metros cúbicos"),
        ("1,50m/s", "uno coma cinco cero metros por segundo"),
        ("1,00 km/h", "uno coma cero cero kilómetro por hora"),
        ("-1\u{a0}m²", "menos un\u{a0}metro cuadrado"),
        (
            "21,01\u{202f}m³",
            "veintiuno coma cero uno\u{202f}metros cúbicos",
        ),
        ("1000000m/s", "un millón de metros por segundo"),
        ("+0,00km/h", "más cero coma cero cero kilómetros por hora"),
        ("1m²😀", "un metro cuadrado cara sonriendo"),
        ("1m/s😀", "1m/s😀"),
        ("1m^2 1km/s 1dm²", "1m^2 1km/s 1dm²"),
        (
            "1cm² -2 mm³",
            "un centímetro cuadrado menos dos milímetros cúbicos",
        ),
        ("1,5\tm² 1 m⁴", "1,5\tm² uno m⁴"),
    ];
    let mut output_result = String::with_capacity(1024);
    let (correct, reservations) = count_reservations(|| {
        let mut correct = true;
        for (input_entry, anticipated) in cases {
            output_result.clear();
            correct &= normalize(
                input_entry,
                NormalizationOptions::default(),
                &mut output_result,
            )
            .is_ok();
            correct &= output_result == anticipated;
        }
        correct
    });
    assert!(correct, "la salida de unidades compuestas no coincide");
    assert_eq!(reservations, 0);
}
