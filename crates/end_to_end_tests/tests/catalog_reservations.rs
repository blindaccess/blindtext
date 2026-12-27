//! Rust reserves of the borrowed query, before and after closing eSpeak.
#![cfg(target_os = "linux")]
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

use std::hint::black_box;

use ffi_espeak::{CatalogVoicesEspeak, PreparationEspeak};
use ffi_linux::{AllocatorCounter, count_reservations};

#[global_allocator]
static ALLOCATOR: AllocatorCounter = AllocatorCounter;

#[test]
fn language_query_does_not_reserve_before_or_after_shutdown() {
    let mut preparation = PreparationEspeak::new_instance().unwrap();
    let catalog = preparation.catalog_voices().unwrap();
    let (_, control) = count_reservations(|| black_box(vec![0_u8; 4096]));
    assert!(control > 0, "el contador no detectó la reserva de control");

    let quantity = check_queries(&catalog);
    let engine = preparation.adopt();
    drop(engine);
    assert_eq!(check_queries(&catalog), quantity);
}

fn check_queries(catalog: &CatalogVoicesEspeak) -> usize {
    let ((quantity, metadata_valid, missing_entries), reservations) = count_reservations(|| {
        let mut quantity = 0_usize;
        let mut metadata_valid = true;
        for match_result in black_box(catalog).per_language(black_box("es-419")) {
            quantity += 1;
            let voice = match_result.voice();
            let language = match_result.language();
            metadata_valid &= !black_box(voice.object_name()).is_empty();
            metadata_valid &= !black_box(voice.identifier()).is_empty();
            metadata_valid &= black_box(language.accessible_label()) == "es-419";
            metadata_valid &= black_box(language.precedence().input_value()) > 0;
        }
        let missing_entries = catalog.per_language(black_box("\0")).count() == 0
            && catalog.per_language(black_box("")).count() == 0;
        (quantity, metadata_valid, missing_entries)
    });
    assert!(quantity > 0, "falta la voz de español latinoamericano");
    assert!(
        metadata_valid && missing_entries,
        "consulta o metadatos inválidos"
    );
    assert_eq!(reservations, 0, "la consulta reservó memoria Rust");
    quantity
}
