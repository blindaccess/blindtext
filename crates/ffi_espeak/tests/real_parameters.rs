//! A single native cycle, with an independent witness and zero-volume recovery.
#![cfg(target_os = "linux")]
#![allow(unsafe_code, clippy::unwrap_used)]

use std::sync::atomic::AtomicBool;

#[path = "support/parameters.rs"]
mod soporte_parameters;
use soporte_parameters::parameters_current;

use ffi_espeak::{
    EngineEspeak, ParametersCurrentEspeak, PreparationEspeak, ResultSynthesis, query_parameters,
    query_parameters_preparation,
};

#[test]
fn real_parameters_survive_recovery_and_shutdown() {
    let mut preparation = PreparationEspeak::new_instance().unwrap();
    let initial_items = query_parameters_preparation(&mut preparation).unwrap();
    assert_eq!(input_values(initial_items), [175, 50, 100]);
    assert_eq!(input_values(initial_items), parameters_current());
    let mut engine = preparation.adopt();
    engine.speed(220).unwrap();
    engine.tone(42).unwrap();
    engine.volume(0).unwrap();
    let adjusted = query_parameters(&mut engine).unwrap();
    assert_eq!(input_values(adjusted), [220, 42, 0]);
    assert_eq!(input_values(adjusted), parameters_current());
    engine.restore_output().unwrap();
    assert_eq!(query_parameters(&mut engine).unwrap(), adjusted);
    assert_eq!(input_values(adjusted), parameters_current());
    engine.volume(100).unwrap();
    let restored_catalog = query_parameters(&mut engine).unwrap();
    assert_eq!(input_values(restored_catalog), [220, 42, 100]);
    assert_eq!(input_values(restored_catalog), parameters_current());
    check_pcm(&mut engine);
    assert_eq!(query_parameters(&mut engine).unwrap(), restored_catalog);
    assert_eq!(input_values(restored_catalog), parameters_current());
    drop(engine);
    assert_eq!(input_values(initial_items), [175, 50, 100]);
    assert_eq!(input_values(adjusted), [220, 42, 0]);
}

fn input_values(parameters: ParametersCurrentEspeak) -> [i32; 3] {
    [parameters.speed(), parameters.tone(), parameters.volume()]
}

fn check_pcm(engine: &mut EngineEspeak) {
    let mut quantity = 0_u32;
    let mut energy = 0.0_f64;
    let upper_bound = engine.frequency().checked_mul(10).unwrap();
    let outcome = engine
        .synthesize(
            c"Los parámetros reales conservan la voz.",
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
