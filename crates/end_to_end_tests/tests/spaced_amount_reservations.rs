//! ISO amounts without reserves, even when each write fails.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

use ffi_linux::{AllocatorCounter, count_reservations};
use messages::{DictionaryEntry, NormalizationOptions, PronunciationDictionary, normalize};
use std::fmt;
use std::hint::black_box;

#[global_allocator]
static ALLOCATOR: AllocatorCounter = AllocatorCounter;

#[test]
fn amounts_and_rejections_do_not_allocate_with_prepared_output() {
    let (_, control) = count_reservations(|| black_box(vec![0_u8; 1024]));
    assert!(control > 0);
    let cases = [
        ("ARS 1 BRL 2", "un peso argentino dos reales brasileños"),
        ("UYU 1,01", "un peso uruguayo con un centésimo"),
        (
            "(UYU\u{202f}-1.000,00).",
            "(menos mil\u{202f}pesos uruguayos con cero centésimos).",
        ),
        ("UYU1.234 1,00uyu", "UYU1.234 1,00uyu"),
        ("-1,01EUR", "menos un euro con un céntimo"),
        ("1.000,01EUR", "mil euros con un céntimo"),
        ("1.000,01 EUR", "mil euros con un céntimo"),
        ("CLP 1.000; CLP1,25", "mil pesos chilenos; CLP1,25"),
        ("PYG 1.000; PYG1,25", "mil guaraníes paraguayos; PYG1,25"),
        (
            "USD\u{202f}21,50",
            "veintiún\u{202f}dólares estadounidenses con cincuenta centavos",
        ),
        ("EUR\u{a0}-1.01", "menos un\u{a0}euro con un céntimo"),
        ("ARS  1000000", "un millón de  pesos argentinos"),
        (
            "USD +0,00",
            "más cero dólares estadounidenses con cero centavos",
        ),
        (
            "ARS \u{a0}\u{202f}21",
            "veintiún \u{a0}\u{202f}pesos argentinos",
        ),
        (
            "(USD 1,00).",
            "(un dólar estadounidense con cero centavos).",
        ),
        ("ARS 01 USD 1,5 EUR 2", "ARS cero uno USD 1,5 dos euros"),
        ("USD\t1 usd 2 3 Eur", "USD\tuno usd dos tres Eur"),
        ("USD 1.000 EUR 1,234", "USD 1.000 EUR 1,234"),
        (
            "USD EUR 1 ARS 2 fin",
            "USD un euro dos pesos argentinos fin",
        ),
        (
            "1 kg USD 21 2m EUR 1,01",
            "un kilogramo veintiún dólares estadounidenses dos metros un euro con un céntimo",
        ),
    ];
    check_amounts_without_reservations(&cases);
}

fn check_amounts_without_reservations(cases: &[(&str, &str)]) {
    let mut output_result = String::with_capacity(1024);
    let (correct, reservations) = count_reservations(|| {
        let mut correct = true;
        for &(input_entry, anticipated) in cases {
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
    assert!(correct, "la salida de importes no coincide");
    assert_eq!(reservations, 0);
}

#[derive(Default)]
struct DestinationCount {
    calls: usize,
    fail_in: usize,
    failures: usize,
    later_items: usize,
}

impl fmt::Write for DestinationCount {
    fn write_str(&mut self, _: &str) -> fmt::Result {
        self.calls += 1;
        if self.failures > 0 {
            self.later_items += 1;
            return Err(fmt::Error);
        }
        if self.calls == self.fail_in {
            self.failures += 1;
            return Err(fmt::Error);
        }
        Ok(())
    }
}

fn check_failures(input_entry: &str, options: NormalizationOptions<'_>) {
    let mut complete_item = DestinationCount::default();
    normalize(input_entry, options, &mut complete_item).unwrap();
    assert!(complete_item.calls > 0);
    for fail_in in 1..=complete_item.calls {
        let mut destination = DestinationCount {
            fail_in,
            ..Default::default()
        };
        let (outcome, reservations) =
            count_reservations(|| normalize(input_entry, options, &mut destination));
        assert_eq!(
            outcome,
            Err(fmt::Error),
            "{input_entry}: escritura {fail_in}"
        );
        assert_eq!(destination.calls, fail_in);
        assert_eq!(destination.failures, 1);
        assert_eq!(destination.later_items, 0);
        assert_eq!(reservations, 0);
    }
}

#[test]
fn write_errors_propagate_without_reserving_or_continuing() {
    let (_, control) = count_reservations(|| black_box(vec![0_u8; 1024]));
    assert!(control > 0);
    for input_entry in [
        "ARS 1",
        "(BRL 1,01).",
        "(UYU 1,01).",
        "(-1,01EUR).",
        "(CLP 1.234).",
        "(-1.234.567,89EUR).",
        "(-1.234.567,89 EUR).",
        "USD\u{202f}1.000,01",
        "USD\u{202f}21,50",
        "EUR\u{a0}-1.01",
        "ARS  1000000",
        "USD +0,00",
        "ARS \u{a0}\u{202f}21",
        "(USD 1,00).",
        "antes USD 1 EUR 2 después",
        "1 kg USD 21 2m EUR 1,01 fin",
        "USD ARS 1",
        "USD 01 EUR 2",
        "ARS 1,5 USD 2",
    ] {
        check_failures(input_entry, NormalizationOptions::default());
    }
}

#[test]
fn prepared_silent_substitute_dictionary_does_not_reserve() {
    let dictionary = PronunciationDictionary::new_item(&[
        DictionaryEntry {
            original: "USD",
            pronunciation: "",
        },
        DictionaryEntry {
            original: "2",
            pronunciation: "ARS 21",
        },
    ]);
    let options = NormalizationOptions {
        dictionary_application: &dictionary,
        ..Default::default()
    };
    let mut output_result = String::with_capacity(1024);
    let (outcome, reservations) =
        count_reservations(|| normalize("USD 1 EUR 2 ARS 3", options, &mut output_result));
    assert_eq!(outcome, Ok(()));
    assert_eq!(output_result, " un euro ARS 21 tres pesos argentinos");
    assert_eq!(reservations, 0);
    check_failures("USD 1 EUR 2 ARS 3", options);
}
