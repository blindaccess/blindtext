//! Measures text normalization by the fast path for simple text, and the rest by the full path
//! (f11.032).
//!
//! uso: `cargo run --release -p mensajes --example medir_normalizacion`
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

fn measure(object_name: &str, spoken_text: &str, options: NormalizationOptions<'_>) {
    let mut destination = String::with_capacity(spoken_text.len() * 2 + 64);
    let mut timing_values = Vec::with_capacity(REPETITIONS);
    if normalize(spoken_text, options, &mut destination).is_err() {
        println!("{object_name}: error de formato en el calentamiento");
        return;
    }
    for _ in 0..REPETITIONS {
        destination.clear();
        let startup_state = Instant::now();
        let outcome = normalize(spoken_text, options, &mut destination);
        let microseconds = startup_state.elapsed().as_secs_f64() * 1_000_000.0;
        if outcome.is_err() {
            println!("{object_name}: error de formato");
            return;
        }
        timing_values.push(microseconds);
    }
    timing_values.sort_by(f64::total_cmp);
    println!(
        "{object_name} ({} caracteres): p50={:.3}us p95={:.3}us p99={:.3}us",
        spoken_text.chars().count(),
        percentile(&timing_values, 50),
        percentile(&timing_values, 95),
        percentile(&timing_values, 99),
    );
}

fn main() {
    // (a) simple focus phrase of about forty characters
    measure(
        "a: frase de foco simple",
        "Guardar como botón los cambios pendientes",
        NormalizationOptions::default(),
    );

    // (b) simple text of about three hundred characters, with accents and ñ
    let long_form = "la señal del pingüino añade una mañana de abril con la canción del niño y la guía de Educación "
        .repeat(3);
    measure(
        "b: texto simple de trescientos",
        &long_form,
        NormalizationOptions::default(),
    );

    // (c) phrase with numbers, a date and an abbreviation: full path by content
    measure(
        "c: números, fecha y abreviatura",
        "el dr. revisó 21 informes el 02/11/2026 a las 09:07 y aprox. 3 personas más",
        NormalizationOptions::default(),
    );

    // (d) the text of (b) forced through the full path with a dictionary that matches nothing
    let entries = [DictionaryEntry {
        original: "inexistente",
        pronunciation: "nada",
    }];
    let dictionary = PronunciationDictionary::new_item(&entries);
    measure(
        "d: el texto simple por la vía completa",
        &long_form,
        NormalizationOptions {
            dictionary_global: &dictionary,
            ..NormalizationOptions::default()
        },
    );
}
