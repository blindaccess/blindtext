#![allow(clippy::unwrap_used)]

use std::error::Error;
use std::sync::atomic::AtomicBool;

use crate::ResultSynthesis;

use super::*;
use crate::ErrorHealthPcmEspeak;

#[test]
fn signal_recovery_failure_is_fatal_and_keeps_typed_cause() {
    let error = ErrorEspeak::HealthRecovery(ErrorHealthPcmEspeak::PcmSilent);
    assert!(!error.is_of_request());
    assert!(!error.allows_restore());
    assert!(matches!(
        error
            .source()
            .unwrap()
            .downcast_ref::<ErrorHealthPcmEspeak>(),
        Some(ErrorHealthPcmEspeak::PcmSilent)
    ));
}

#[test]
fn recoverable_c_causes_do_not_recursively_recover_sentinel() {
    for (current_status, submission, recoverable) in
        [(0x1000_10ff, true, false), (0x1000_04ff, false, true)]
    {
        let source_object = ErrorEspeak::State {
            operation: "sintetizar",
            current_status,
        };
        assert_eq!(source_object.is_of_request(), submission);
        assert_eq!(source_object.allows_restore(), recoverable);
        let error = ErrorEspeak::HealthRecovery(ErrorHealthPcmEspeak::Synthesis {
            source_object: Box::new(source_object),
        });
        assert!(!error.is_of_request());
        assert!(!error.allows_restore());
        let health = error.source().unwrap();
        assert!(health.is::<ErrorHealthPcmEspeak>());
        let original = health
            .source()
            .unwrap()
            .downcast_ref::<Box<ErrorEspeak>>()
            .unwrap();
        assert!(matches!(original.as_ref(),
            ErrorEspeak::State { operation: "sintetizar", current_status: delivered_value } if *delivered_value == current_status
        ));
    }
}

// Called from the only existing native cycle, without reinitializing C.
pub(in crate::linux) fn check_volume_zero(engine: &mut EngineEspeak, cancel: &AtomicBool) {
    let preceding = engine.confirmed_values;
    engine.speed(210).unwrap();
    engine.tone(72).unwrap();
    engine.volume(0).unwrap();
    let expected_values = engine.confirmed_values;
    engine.restore_output().unwrap();
    assert_eq!(engine.confirmed_values, expected_values);
    assert_eq!(engine.parameters_current().unwrap(), expected_values);
    assert!(!there_is_signal(engine, cancel));
    engine.volume(55).unwrap();
    assert!(there_is_signal(engine, cancel));
    for setting in preceding {
        engine.apply_setting(setting).unwrap();
    }
    assert_eq!(engine.parameters_current().unwrap(), preceding);
}

fn there_is_signal(engine: &mut EngineEspeak, cancel: &AtomicBool) -> bool {
    let mut event_signal = false;
    let outcome = engine
        .synthesize(
            c"a",
            |block_segment| {
                event_signal |= block_segment
                    .iter()
                    .any(|demonstration| *demonstration != 0);
                true
            },
            cancel,
        )
        .unwrap();
    assert_eq!(outcome, ResultSynthesis::Finished);
    event_signal
}
