//! A real cycle: explicit selection, identity and recovery with zero volume.
#![cfg(target_os = "linux")]
#![allow(unsafe_code, clippy::unwrap_used, clippy::expect_used)]

use ffi_espeak::{
    CatalogVoicesEspeak, EngineEspeak, InitialVoice, LabelEspeak, PreparationEspeak,
    ResultSynthesis, SpeechEspeak, query_parameters,
};
use libloading::Library;
use std::ffi::{CStr, c_char};
use std::sync::atomic::AtomicBool;

#[repr(C)]
struct SpeechC {
    object_name: *const c_char,
    languages: *const c_char,
    identifier: *const c_char,
}

// A language that eSpeak does not have is told, and the one of before goes on.
fn check_languages(preparation: &mut PreparationEspeak) {
    assert_eq!(identity_current().0, "English (America)");
    let nowhere = LabelEspeak::new("xx-nowhere").unwrap();
    assert!(!preparation.speak_in(InitialVoice::Of(nowhere)));
    assert_eq!(identity_current().0, "English (America)");
    assert!(preparation.speak_in(InitialVoice::Spanish));
    assert_ne!(identity_current().0, "English (America)");
    assert!(preparation.speak_in(InitialVoice::English));
    assert_eq!(identity_current().0, "English (America)");
}

fn american_voice(snapshot: &CatalogVoicesEspeak) -> &SpeechEspeak {
    snapshot
        .voices()
        .iter()
        .find(|v| {
            v.object_name() == "English (America)"
                && v.languages()
                    .iter()
                    .any(|i| i.accessible_label() == "en-us")
        })
        .expect("falta English (America) con etiqueta en-us")
}

#[test]
fn selection_and_recovery_preserve_identity_and_parameters() {
    let mut preparation = PreparationEspeak::with_initial_voice(
        PreparationEspeak::CHUNK_MS_PER_OMISSION,
        InitialVoice::English,
    )
    .unwrap();
    check_languages(&mut preparation);
    let snapshot = preparation.catalog_voices().unwrap();
    let castilian_language = snapshot.per_language("es-419").next().unwrap();
    let preparation = preparation
        .select_speech(castilian_language.voice())
        .unwrap();
    assert_eq!(
        identity_current(),
        (
            castilian_language.voice().object_name().to_owned(),
            castilian_language.voice().identifier().to_owned()
        )
    );
    let voice = american_voice(&snapshot);
    let identity = (
        voice.object_name().to_owned(),
        voice.identifier().to_owned(),
    );
    let preparation = preparation.select_speech(voice).unwrap();
    assert_eq!(identity_current(), identity);
    let mut engine = preparation.adopt();
    check_pcm(&mut engine);
    engine.speed(220).unwrap();
    engine.tone(42).unwrap();
    engine.volume(0).unwrap();
    engine.restore_output().unwrap();
    assert_eq!(identity_current(), identity);
    let parameters = query_parameters(&mut engine).unwrap();
    assert_eq!(
        (parameters.speed(), parameters.tone(), parameters.volume()),
        (220, 42, 0)
    );
    engine.volume(100).unwrap();
    check_pcm(&mut engine);
    drop(engine);
    assert!(
        snapshot
            .voices()
            .iter()
            .any(|v| v.object_name() == identity.0)
    );
}

fn identity_current() -> (String, String) {
    // SAFETY: the preparation or exclusive engine is alive and is not mutated during the copy.
    unsafe {
        let library = Library::new("libespeak-ng.so.1").unwrap();
        let current_item = library
            .get::<unsafe extern "C" fn() -> *const SpeechC>(b"espeak_GetCurrentVoice\0")
            .unwrap();
        let voice = current_item().as_ref().unwrap();
        (
            CStr::from_ptr(voice.object_name)
                .to_str()
                .unwrap()
                .to_owned(),
            CStr::from_ptr(voice.identifier)
                .to_str()
                .unwrap()
                .to_owned(),
        )
    }
}

fn check_pcm(engine: &mut EngineEspeak) {
    let mut samples = 0_usize;
    let mut event_signal = false;
    let outcome = engine
        .synthesize(
            c"a",
            |block_segment| {
                samples += block_segment.len();
                event_signal |= block_segment.iter().any(|m| *m != 0);
                true
            },
            &AtomicBool::new(false),
        )
        .unwrap();
    assert_eq!(outcome, ResultSynthesis::Finished);
    assert!(samples > 0 && event_signal);
}
