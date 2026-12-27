//! A single native cycle: reused catalog, intact parameters and subsequent PCM.
#![cfg(target_os = "linux")]
#![allow(unsafe_code, clippy::unwrap_used)]

use std::sync::atomic::AtomicBool;

#[path = "support/parameters.rs"]
mod soporte_parameters;
use soporte_parameters::parameters_current;

use ffi_espeak::{CatalogVoicesEspeak, EngineEspeak, PreparationEspeak, ResultSynthesis};

#[test]
fn real_snapshot_survives_queries_adoption_and_shutdown() {
    let mut preparation = PreparationEspeak::new_instance().unwrap();
    let parameters = parameters_current();
    assert_eq!(parameters, [175, 50, 100]);
    let first_entry = preparation.catalog_voices().unwrap();
    assert!(contains_spanish_latin_american(&first_entry));
    check_query_language(&first_entry);
    let preserved = first_entry.clone();
    let second_entry = preparation.catalog_voices().unwrap();
    assert_eq!(first_entry, second_entry);
    assert_eq!(first_entry, preserved);
    assert_eq!(parameters_current(), parameters);
    let mut engine = preparation.adopt();
    assert_eq!(parameters_current(), parameters);
    check_pcm(&mut engine);
    assert_eq!(parameters_current(), parameters);
    drop(engine);
    // The C library already freed the voices: only proprietary metadata is read.
    assert_eq!(first_entry, preserved);
    assert_eq!(first_entry, second_entry);
    assert!(contains_spanish_latin_american(&preserved));
    check_query_language(&preserved);
}

fn check_query_language(catalog: &CatalogVoicesEspeak) {
    let expected_items: Vec<_> = catalog
        .voices()
        .iter()
        .flat_map(|voice| {
            voice
                .languages()
                .iter()
                .filter(|language| language.accessible_label() == "es-419")
                .map(move |language| (voice, language))
        })
        .collect();
    let retrieved_items: Vec<_> = catalog.per_language("es-419").collect();
    assert_eq!(retrieved_items.len(), expected_items.len());
    for (retrieved, (voice, language)) in retrieved_items.iter().zip(expected_items) {
        assert!(std::ptr::eq(retrieved.voice(), voice));
        assert!(std::ptr::eq(retrieved.language(), language));
        assert_eq!(retrieved.language().precedence(), language.precedence());
    }
    assert_eq!(catalog.per_language("").count(), 0);
}

fn contains_spanish_latin_american(catalog: &CatalogVoicesEspeak) -> bool {
    catalog.voices().iter().any(|voice| {
        voice
            .languages()
            .iter()
            .any(|language| language.accessible_label() == "es-419")
    })
}

fn check_pcm(engine: &mut EngineEspeak) {
    let mut quantity = 0_u32;
    let mut energy = 0.0_f64;
    let upper_bound = engine.frequency().checked_mul(10).unwrap();
    let outcome = engine
        .synthesize(
            c"El catálogo conserva la voz y sus parámetros.",
            |samples| {
                quantity += u32::try_from(samples.len()).unwrap();
                for &demonstration in samples {
                    energy += f64::from(demonstration).powi(2);
                }
                quantity < upper_bound
            },
            &AtomicBool::new(false),
        )
        .unwrap();
    assert_eq!(outcome, ResultSynthesis::Finished);
    assert!(quantity > 0 && quantity < upper_bound);
    assert!(energy.is_finite() && energy > 0.0);
}
