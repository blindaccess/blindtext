//! Measures text normalization by the fast path for simple text, and the rest by the full path
//! (f11.032).
//!
//! Usage: `cargo run --release -p messages --example measure_normalization`
//!
//! Each case normalizes 20,000 times over a reused `String` with capacity reserved in advance, and
//! publishes p50, p95 and p99 per call in microseconds. Cases (a) and (b) are simple text and take
//! the fast path; (c) has numbers, a date and an abbreviation, and (d) is the text of (b) with a
//! dictionary that matches no word, forcing it through the full path. It is a measurement example:
//! it prints to standard output and does not go through the message catalog.

use std::time::Instant;

use messages::{DictionaryEntry, NormalizationOptions, PronunciationDictionary, normalize};

/// Measured calls per case.
const REPETITIONS: usize = 20_000;

/// Nearest-rank percentile, like the project's latency summaries.
fn percentile(in_order: &[f64], percentage: usize) -> f64 {
    let range_extent = in_order
        .len()
        .saturating_mul(percentage)
        .div_ceil(100)
        .max(1);
    let item_index = range_extent.min(in_order.len()).saturating_sub(1);
    in_order.get(item_index).copied().unwrap_or(0.0)
}

/// A phrase with what has to come out of it.
struct Case<'a> {
    name: &'a str,
    text: &'a str,
    expected: &'a str,
    options: NormalizationOptions<'a>,
}

/// Measures a case with the normalizer given. A call that fails, or that writes something else, leaves the
/// whole case without figures.
fn measure(
    case: &Case<'_>,
    normalizer: impl Fn(&str, NormalizationOptions<'_>, &mut String) -> std::fmt::Result,
) -> Result<String, String> {
    let (name, text) = (case.name, case.text);
    let mut destination = String::with_capacity(text.len() * 2 + 64);
    let mut timing_values = Vec::with_capacity(REPETITIONS);
    // the first call is the warm-up
    for repetition in 0..=REPETITIONS {
        destination.clear();
        let startup_state = Instant::now();
        let outcome = normalizer(text, case.options, &mut destination);
        let microseconds = startup_state.elapsed().as_secs_f64() * 1_000_000.0;
        outcome.map_err(|_| format!("{name}: error de formato"))?;
        if destination != case.expected {
            return Err(format!("{name}: salió {destination:?}"));
        }
        if repetition > 0 {
            timing_values.push(microseconds);
        }
    }
    timing_values.sort_by(f64::total_cmp);
    Ok(format!(
        "{name} ({} caracteres): p50={:.3}us p95={:.3}us p99={:.3}us",
        text.chars().count(),
        percentile(&timing_values, 50),
        percentile(&timing_values, 95),
        percentile(&timing_values, 99),
    ))
}

fn main() -> Result<(), String> {
    let long_form = "la señal del pingüino añade una mañana de abril con la canción del niño y la guía de Educación "
        .repeat(3);
    // a dictionary that matches nothing, which still asks for the full path
    let entries = [DictionaryEntry {
        original: "inexistente",
        pronunciation: "nada",
    }];
    let dictionary = PronunciationDictionary::new(&entries);
    let usual = NormalizationOptions::default();
    let simple = "Guardar como botón los cambios pendientes";
    let cases = [
        // (a) simple focus phrase of about forty characters
        Case {
            name: "a: frase de foco simple",
            text: simple,
            expected: simple,
            options: usual,
        },
        // (b) simple text of about three hundred characters, with accents and ñ
        Case {
            name: "b: texto simple de trescientos",
            text: &long_form,
            expected: &long_form,
            options: usual,
        },
        // (c) phrase with numbers, a date and an abbreviation: full path by content
        Case {
            name: "c: números, fecha y abreviatura",
            text: "el dr. revisó 21 informes el 02/11/2026 a las 09:07 y aprox. 3 personas más",
            expected: "el doctor revisó veintiún informes el dos de noviembre de dos mil veintiséis a las nueve horas, siete minutos y aproximadamente tres personas más",
            options: usual,
        },
        // (d) the text of (b) forced through the full path
        Case {
            name: "d: el texto simple por la vía completa",
            text: &long_form,
            expected: &long_form,
            options: NormalizationOptions {
                dictionary_global: &dictionary,
                ..usual
            },
        },
    ];
    for case in &cases {
        println!("{}", measure(case, normalize)?);
    }
    Ok(())
}

#[cfg(test)]
mod test_suite {
    use std::cell::Cell;

    use super::*;

    // Nobody publishes how long it takes to write nothing, or to fail after the first call.
    #[test]
    fn only_a_right_text_has_figures() {
        let case = Case {
            name: "case",
            text: "hola",
            expected: "hola",
            options: NormalizationOptions::default(),
        };
        assert!(measure(&case, normalize).is_ok());
        assert!(measure(&case, |_, _, _| Ok(())).is_err());
        let calls = Cell::new(0);
        let fails_later = |text: &str, _: NormalizationOptions<'_>, out: &mut String| {
            calls.set(calls.get() + 1);
            out.push_str(text);
            if calls.get() > 2 {
                Err(std::fmt::Error)
            } else {
                Ok(())
            }
        };
        assert!(measure(&case, fails_later).is_err());
    }
}
