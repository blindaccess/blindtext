//! Real voice in a separate executable, through the single global cycle.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)] // a failure of the adapter has to fail the real test.

use std::time::{Duration, Instant};

use application_layer::SpeechEngine;
use domain::Priority;
use ffi_espeak::PreparationEspeak;
use infrastructure_speech::{ConfigurationEspeak, Espeak, SettingEspeak};

#[test]
fn real_espeak_outputs_pcm_on_pull_and_accepts_next_announcement_after_cancel() {
    // Before the own worker; no other test of this binary uses C.
    let preparation = PreparationEspeak::new().unwrap();
    let mut engine = Espeak::make(preparation, ConfigurationEspeak::default()).unwrap();
    assert!(engine.frequency() > 0);
    engine.launch("hola mundo", Priority::Enqueue).unwrap();
    consume(&mut engine);
    engine
        .launch("este anuncio se cancela", Priority::Enqueue)
        .unwrap();
    engine.cancel().unwrap();
    engine
        .launch("segundo anuncio", Priority::Interrupt)
        .unwrap();
    consume(&mut engine);
    cut_from_another_thread(&mut engine);
    engine
        .launch("voz nueva despues del corte externo", Priority::Removal)
        .unwrap();
    consume(&mut engine);
    check_parameters_in_live(&mut engine);
    check_keys_in_live(&mut engine);
    // drop/join happens on this test's control thread.
}

// External cut while the worker produces PCM; only the frontend consumes.
fn cut_from_another_thread(engine: &mut Espeak) {
    engine
        .launch(
            "este anuncio prolongado queda invalidado por otra entrada",
            Priority::Enqueue,
        )
        .unwrap();
    let upper_bound = Instant::now() + Duration::from_secs(10);
    let mut samples = [0.0; 17];
    loop {
        assert!(
            Instant::now() < upper_bound,
            "no llego pcm anterior al corte"
        );
        if engine.synthesize(&mut samples).unwrap().samples > 0 {
            break;
        }
        std::thread::park_timeout(Duration::from_millis(1));
    }
    let control = engine.control();
    std::thread::scope(|context_extent| {
        context_extent
            .spawn(|| control.cut_off().unwrap())
            .join()
            .unwrap();
    });
    loop {
        assert!(
            Instant::now() < upper_bound,
            "no termino descarte por corte"
        );
        let audio_chunk = engine.synthesize(&mut samples).unwrap();
        assert_eq!(audio_chunk.samples, 0, "pcm anterior reaparecio tras corte");
        if audio_chunk.completed_record {
            break;
        }
        std::thread::park_timeout(Duration::from_millis(1));
    }
}

fn consume(engine: &mut Espeak) -> usize {
    let (total, no_null) = collect_speech(engine);
    assert!(total > 0 && no_null);
    total
}

fn collect_speech(engine: &mut Espeak) -> (usize, bool) {
    let upper_bound = Instant::now() + Duration::from_secs(10);
    let mut samples = [0.0; 137];
    let mut total = 0;
    let mut no_null = false;
    loop {
        assert!(Instant::now() < upper_bound, "no llego fin explicito");
        let audio_chunk = engine.synthesize(&mut samples).unwrap();
        assert!(audio_chunk.samples <= samples.len());
        total += audio_chunk.samples;
        for demonstration in &samples[..audio_chunk.samples] {
            assert!(demonstration.is_finite() && (-1.0..=1.0).contains(demonstration));
            no_null |= *demonstration != 0.0;
        }
        if audio_chunk.completed_record {
            break;
        }
        if audio_chunk.samples == 0 {
            std::thread::park_timeout(Duration::from_millis(1));
        }
    }
    (total, no_null)
}

fn check_parameters_in_live(engine: &mut Espeak) {
    const TEXT: &str = "esta misma frase permite comprobar el cambio de velocidad";
    let speed_slow = engine.adjust(SettingEspeak::speed(80).unwrap()).unwrap();
    let tone = engine.adjust(SettingEspeak::tone(60).unwrap()).unwrap();
    engine.launch(TEXT, Priority::Enqueue).unwrap();
    let sluggish_response = consume(engine);
    assert!(engine.setting_applied(speed_slow).unwrap());
    assert!(engine.setting_applied(tone).unwrap());

    let speed_fast = engine.adjust(SettingEspeak::speed(450).unwrap()).unwrap();
    assert!(speed_fast > tone);
    engine.launch(TEXT, Priority::Enqueue).unwrap();
    let quick = consume(engine);
    assert!(engine.setting_applied(speed_fast).unwrap());
    assert!(
        sluggish_response > quick,
        "el ajuste previo al texto no redujo las muestras sintetizadas"
    );
    println!("muestras para misma frase: velocidad80={sluggish_response}, velocidad450={quick}");

    let quiet = engine.adjust(SettingEspeak::volume(0).unwrap()).unwrap();
    engine.launch(TEXT, Priority::Enqueue).unwrap();
    let (_, no_null) = collect_speech(engine);
    assert!(engine.setting_applied(quiet).unwrap());
    assert!(!no_null, "el volumen cero no produjo silencio");
    let audible = engine.adjust(SettingEspeak::volume(100).unwrap()).unwrap();
    engine.launch(TEXT, Priority::Enqueue).unwrap();
    consume(engine);
    assert!(engine.setting_applied(audible).unwrap());
}

fn check_keys_in_live(engine: &mut Espeak) {
    engine.start_key("a", Priority::Enqueue).unwrap();
    consume(engine);
    let setting = engine.adjust(SettingEspeak::tone(65).unwrap()).unwrap();
    let volume = engine.adjust(SettingEspeak::volume(100).unwrap()).unwrap();
    engine.start_key("Return", Priority::Enqueue).unwrap();
    consume(engine);
    assert!(engine.setting_applied(setting).unwrap());
    assert!(engine.setting_applied(volume).unwrap());
    engine.start_key("a", Priority::Enqueue).unwrap();
    engine.control().cut_off().unwrap();
    engine
        .launch("texto posterior al corte de tecla", Priority::Removal)
        .unwrap();
    consume(engine);
    assert!(engine.setting_applied(volume).unwrap());
    engine.start_key("Return", Priority::Enqueue).unwrap();
    engine.cancel().unwrap();
    engine
        .launch("texto posterior a cancelar tecla", Priority::Interrupt)
        .unwrap();
    consume(engine);
}
