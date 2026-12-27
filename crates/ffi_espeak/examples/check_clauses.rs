//! Run on Debian with the Piper extension and the voice data installed.
#![allow(clippy::unwrap_used)]

#[cfg(target_os = "linux")]
use std::ops::ControlFlow;

#[cfg(target_os = "linux")]
use ffi_espeak::PreparationEspeak;

#[cfg(target_os = "linux")]
fn main() {
    let mut engine = PreparationEspeak::new_instance().unwrap().adopt();
    let mut area = [0; 256];
    let mut clauses = Vec::new();
    let end_point = engine
        .phonemize_clauses(
            c"pingüino, acción; mañana: sí.",
            &mut area,
            || true,
            |c| {
                assert!(!c.ipa.contains('_'));
                if !c.ipa.is_empty() {
                    clauses.push(c.terminator & 0x000f_ffff);
                }
                ControlFlow::<()>::Continue(())
            },
        )
        .unwrap();
    assert_eq!(end_point, ControlFlow::Continue(()));
    assert_eq!(
        clauses,
        [0x0004_1014, 0x0004_101e, 0x0004_001e, 0x0008_0028]
    );

    let written_items = engine.phonemize(c"hola", &mut area, || true).unwrap();
    assert!(area[..written_items].contains(&b'_'));
}

#[cfg(not(target_os = "linux"))]
fn main() {
    std::process::exit(2);
}
