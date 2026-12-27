//! An isolated cycle with the library and real Linux data.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use ffi_espeak::{PreparationEspeak, ResultSynthesis};
use std::sync::atomic::{AtomicBool, Ordering};

#[test]
fn characters_and_cancellation_reuse_cycle() {
    let mut engine = PreparationEspeak::new_instance().unwrap().adopt();
    let cancel = AtomicBool::new(false);
    for character in ['a', 'ñ', '😀'] {
        let mut samples = 0;
        let mut event_signal = false;
        let outcome = engine
            .synthesize_character(
                character,
                |block_segment| {
                    samples += block_segment.len();
                    event_signal |= block_segment
                        .iter()
                        .any(|demonstration| *demonstration != 0);
                    true
                },
                &cancel,
            )
            .unwrap();
        assert_eq!(outcome, ResultSynthesis::Finished, "{character}");
        assert!(samples > 0 && event_signal, "{character}");
    }
    cancel.store(true, Ordering::Release);
    assert_eq!(
        engine.synthesize_character('a', |_| true, &cancel).unwrap(),
        ResultSynthesis::CancelledItem
    );
    cancel.store(false, Ordering::Release);
    assert_eq!(
        engine
            .synthesize_character('a', |_| false, &cancel)
            .unwrap(),
        ResultSynthesis::StoppedPerReceiver
    );
    assert_eq!(
        engine.synthesize_character('a', |_| true, &cancel).unwrap(),
        ResultSynthesis::Finished
    );
}
