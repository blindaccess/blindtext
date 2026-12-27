//! Playback from cache with real voice, settings and cut.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use application_layer::SpeechEngine;
use domain::Priority;
use ffi_espeak::PreparationEspeak;
use infrastructure_speech::{ConfigurationEspeak, Espeak, SettingEspeak, hits_cache_espeak};

#[test]
fn preserves_pcm_and_respects_mode_settings_and_cutoff() {
    let preparation = PreparationEspeak::new_instance().unwrap();
    let mut engine = Espeak::make(preparation, ConfigurationEspeak::default()).unwrap();
    check_repetition_and_mode(&mut engine);
    check_change_of_volume(&mut engine);
    check_cutoff(&mut engine);
}

fn check_repetition_and_mode(engine: &mut Espeak) {
    engine.launch("a", Priority::Enqueue).unwrap();
    let original = read_pcm(engine);
    assert!(original.iter().any(|&demonstration| demonstration != 0.0));
    assert_eq!(hits_cache_espeak(engine), 0);
    engine.launch("a", Priority::Enqueue).unwrap();
    assert_eq!(read_pcm(engine), original);
    assert_eq!(hits_cache_espeak(engine), 1);

    engine.start_key("a", Priority::Enqueue).unwrap();
    let key_button = read_pcm(engine);
    assert!(key_button.iter().any(|&demonstration| demonstration != 0.0));
    assert_eq!(hits_cache_espeak(engine), 1);
    engine.start_key("a", Priority::Enqueue).unwrap();
    assert_eq!(read_pcm(engine), key_button);
    assert_eq!(hits_cache_espeak(engine), 2);
}

fn check_change_of_volume(engine: &mut Espeak) {
    let quiet = engine.adjust(SettingEspeak::volume(0).unwrap()).unwrap();
    engine.launch("a", Priority::Enqueue).unwrap();
    assert!(
        read_pcm(engine)
            .iter()
            .all(|&demonstration| demonstration == 0.0)
    );
    assert!(engine.setting_applied(quiet).unwrap());
    assert_eq!(hits_cache_espeak(engine), 2);

    let volume = engine.adjust(SettingEspeak::volume(100).unwrap()).unwrap();
    engine.launch("a", Priority::Enqueue).unwrap();
    assert!(
        read_pcm(engine)
            .iter()
            .any(|&demonstration| demonstration != 0.0)
    );
    assert!(engine.setting_applied(volume).unwrap());
    assert_eq!(hits_cache_espeak(engine), 2);
}

fn check_cutoff(engine: &mut Espeak) {
    engine.launch("a", Priority::Enqueue).unwrap();
    let upper_bound = Instant::now() + Duration::from_secs(5);
    loop {
        assert!(Instant::now() < upper_bound, "el acierto no produjo PCM");
        if engine.synthesize(&mut [0.0]).unwrap().samples > 0 {
            break;
        }
        std::thread::sleep(Duration::from_micros(200));
    }
    assert_eq!(hits_cache_espeak(engine), 3);
    engine.control().cut_off().unwrap();
    assert_eq!(read_pcm(engine), [] as [f32; 0]);
}

fn read_pcm(engine: &mut Espeak) -> Vec<f32> {
    let upper_bound = Instant::now() + Duration::from_secs(5);
    let mut outcome = Vec::new();
    let mut samples = [0.0; 257];
    loop {
        assert!(Instant::now() < upper_bound, "la orden de voz no terminó");
        let audio_chunk = engine.synthesize(&mut samples).unwrap();
        outcome.extend_from_slice(&samples[..audio_chunk.samples]);
        if audio_chunk.completed_record {
            return outcome;
        }
        if audio_chunk.samples == 0 {
            std::thread::sleep(Duration::from_micros(200));
        }
    }
}
