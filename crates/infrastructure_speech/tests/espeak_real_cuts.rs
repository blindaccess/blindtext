//! Long lines cut one after another, as when somebody moves down a page without waiting.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use std::thread;
use std::time::{Duration, Instant};

use application_layer::SpeechEngine;
use domain::Priority;
use ffi_espeak::PreparationEspeak;
use infrastructure_speech::{ConfigurationEspeak, Espeak};

// Longer than the audio that the ring holds, so no line reaches its end.
const LINE: &str = "un renglón largo de la página, con texto de sobra para que la voz nunca \
                    llegue al final antes de que se pulse la tecla siguiente";
// Several times the places for unfinished phrases.
const LINES: usize = 300;
const FILL: Duration = Duration::from_millis(3);

#[test]
fn cutting_hundreds_of_long_lines_does_not_silence_the_voice() {
    let preparation = PreparationEspeak::new_instance().unwrap();
    let mut engine = Espeak::make(preparation, ConfigurationEspeak::default()).unwrap();
    let control = engine.control();
    for line in 1..=LINES {
        let accepted = engine.launch(LINE, Priority::Interrupt);
        assert!(accepted.is_ok(), "line {line} was rejected: {accepted:?}");
        // The voice refills its ring before and after the first sound.
        thread::sleep(FILL);
        wait_for_sound(&mut engine, line);
        thread::sleep(FILL);
        control.cut_off().unwrap();
    }
}

// Read until the line sounds.
fn wait_for_sound(engine: &mut Espeak, line: usize) {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut samples = [0.0; 512];
    while engine.synthesize(&mut samples).unwrap().samples == 0 {
        assert!(Instant::now() < deadline, "line {line} never sounded");
        thread::park_timeout(Duration::from_millis(1));
    }
}
