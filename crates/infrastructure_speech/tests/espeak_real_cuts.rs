//! Long lines cut one after another, as when somebody moves down a page without waiting.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::thread;
use std::time::{Duration, Instant};

use application_layer::SpeechEngine;
use domain::Priority;
use ffi_espeak::PreparationEspeak;
use infrastructure_speech::engine_reader::{EngineReader, take_start_order};
use infrastructure_speech::{ConfigurationEspeak, Espeak};

// Longer than the audio that the ring holds, so no line reaches its end.
const LINE: &str = "un renglón largo de la página, con texto de sobra para que la voz nunca \
                    llegue al final antes de que se pulse la tecla siguiente";
// Several times the places for unfinished phrases.
const LINES: usize = 300;
const FILL: Duration = Duration::from_millis(3);

#[test]
fn cutting_hundreds_of_long_lines_does_not_silence_the_voice() {
    let preparation = PreparationEspeak::new().unwrap();
    let engine = Espeak::make(preparation, ConfigurationEspeak::default()).unwrap();
    let control = engine.control();
    let mut engine = EngineReader::Espeak(engine);
    for line in 1..=LINES {
        let accepted = engine.launch(LINE, Priority::Interrupt);
        assert!(accepted.is_ok(), "line {line} was rejected: {accepted:?}");
        // The voice refills its ring before and after the first sound.
        thread::sleep(FILL);
        // what is heard belongs to this line, and not to the one that was cut
        assert_eq!(wait_for_sound(&mut engine, line), line as u64);
        thread::sleep(FILL);
        control.cut_off().unwrap();
    }
    // after all of them, a phrase is still said to its end
    engine
        .launch("Otra frase.", Priority::Interrupt)
        .expect("the last phrase was rejected");
    assert_eq!(wait_for_sound(&mut engine, LINES + 1), LINES as u64 + 1);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !engine.synthesize(&mut [0.0; 512]).unwrap().completed_record {
        assert!(Instant::now() < deadline, "the last phrase never ended");
        thread::park_timeout(Duration::from_millis(1));
    }
}

// Read until something sounds, and tell which order the samples are of. Every block since the cut is of
// that order, also the silent ones, and none goes before its beginning.
fn wait_for_sound(engine: &mut EngineReader, line: usize) -> u64 {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut samples = [0.0_f32; 512];
    let mut order = None;
    loop {
        let length = engine.synthesize_per_order(&mut samples).unwrap().samples;
        order = take_start_order(engine).or(order);
        if length > 0 {
            let id = order.expect("samples without their beginning");
            assert_eq!(id, line as u64, "samples of a line that was cut");
        }
        if samples[..length].iter().any(|sample| *sample != 0.0) {
            return order.expect("a sound without its beginning");
        }
        assert!(Instant::now() < deadline, "line {line} never sounded");
        if length == 0 {
            thread::park_timeout(Duration::from_millis(1));
        }
    }
}
