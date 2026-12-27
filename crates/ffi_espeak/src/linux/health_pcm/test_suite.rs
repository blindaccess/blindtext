#![allow(clippy::unwrap_used)]

use std::error::Error;

use super::*;

#[test]
fn positive_signal_does_not_stop_receiver_and_requires_full_shutdown() {
    let mut probe = ProbePcm::new_instance(2);
    assert!(probe.receive(&[0, 7]));
    assert!(probe.receive(&[0, 0]));
    assert!(probe.receive(&[]));
    assert_eq!(probe.quantity, 4);
    assert!(probe.shut(ResultSynthesis::Finished).is_ok());
}

#[test]
fn no_samples_and_silent_pcm_are_distinct_failures() {
    let mut empties = ProbePcm::new_instance(1);
    assert!(empties.receive(&[]));
    assert!(matches!(
        empties.shut(ResultSynthesis::Finished),
        Err(ErrorHealthPcmEspeak::WithoutSamples)
    ));
    let mut quiet_mode = ProbePcm::new_instance(1);
    assert!(quiet_mode.receive(&[0, 0, 0]));
    assert!(matches!(
        quiet_mode.shut(ResultSynthesis::Finished),
        Err(ErrorHealthPcmEspeak::PcmSilent)
    ));
}

#[test]
fn accepts_exact_limit_and_rejects_next_sample_without_reopening() {
    let mut exact_match = ProbePcm::new_instance(1);
    assert!(exact_match.receive(&[1, 0]));
    assert!(exact_match.receive(&[0, 0, 0]));
    assert!(exact_match.shut(ResultSynthesis::Finished).is_ok());
    let mut over_threshold = ProbePcm::new_instance(1);
    assert!(over_threshold.receive(&[1, 0, 0, 0, 0]));
    assert!(!over_threshold.receive(&[0]));
    assert!(!over_threshold.receive(&[]));
    assert_eq!(over_threshold.quantity, 5);
    assert!(matches!(
        over_threshold.shut(ResultSynthesis::StoppedPerReceiver),
        Err(ErrorHealthPcmEspeak::LimitSamples { greatest: 5 })
    ));
}

#[test]
fn overlarge_block_is_rejected_atomically() {
    let mut probe = ProbePcm::new_instance(1);
    assert!(!probe.receive(&[1, 1, 1, 1, 1, 1]));
    assert_eq!(probe.quantity, 0);
    assert!(!probe.no_null);
    assert!(matches!(
        probe.shut(ResultSynthesis::Finished),
        Err(ErrorHealthPcmEspeak::LimitSamples { greatest: 5 })
    ));
}

#[test]
fn maximum_frequency_does_not_overflow_sample_limit() {
    let mut probe = ProbePcm::new_instance(u32::MAX);
    assert_eq!(probe.greatest, 21_474_836_475);
    assert!(probe.receive(&[i16::MIN, i16::MAX]));
    assert!(probe.shut(ResultSynthesis::Finished).is_ok());
}

#[test]
fn cancellation_and_stop_are_not_health_even_with_signal() {
    for outcome in [
        ResultSynthesis::CancelledItem,
        ResultSynthesis::StoppedPerReceiver,
    ] {
        let mut probe = ProbePcm::new_instance(1);
        assert!(probe.receive(&[-1]));
        assert!(matches!(
            probe.shut(outcome),
            Err(ErrorHealthPcmEspeak::SynthesisNoFinished { outcome: delivered_value })
                if delivered_value == outcome
        ));
    }
}

#[test]
fn sentinel_failures_block_request_and_reset() {
    for failure in [
        ErrorHealthPcmEspeak::WithoutSamples,
        ErrorHealthPcmEspeak::PcmSilent,
        ErrorHealthPcmEspeak::LimitSamples { greatest: 5 },
        ErrorHealthPcmEspeak::SynthesisNoFinished {
            outcome: ResultSynthesis::CancelledItem,
        },
    ] {
        let error = ErrorEspeak::from(failure);
        assert!(!error.is_of_request());
        assert!(!error.allows_restore());
        assert!(error.source().unwrap().is::<ErrorHealthPcmEspeak>());
    }
}

#[test]
fn classifiable_c_causes_remain_build_failures_with_source() {
    for (current_status, submission, recoverable) in
        [(0x1000_10ff, true, false), (0x1000_04ff, false, true)]
    {
        let source_object = ErrorEspeak::State {
            operation: "sintetizar",
            current_status,
        };
        assert_eq!(source_object.is_of_request(), submission);
        assert_eq!(source_object.allows_restore(), recoverable);
        let error = ErrorEspeak::from(ErrorHealthPcmEspeak::Synthesis {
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
        assert!(matches!(
            original.as_ref(),
            ErrorEspeak::State { operation: "sintetizar", current_status: delivered_value } if *delivered_value == current_status
        ));
        assert_eq!(original.is_of_request(), submission);
        assert_eq!(original.allows_restore(), recoverable);
    }
}
