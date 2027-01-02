//! Real phonemes service on the same thread that owns the voice.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use application_layer::SpeechEngine;
use domain::Priority;
use ffi_espeak::PreparationEspeak;
use infrastructure_speech::{
    ConfigurationEspeak, ErrorPhonemes, Espeak, IdPhonemes, StatePhonemes, request_ipa_daniela,
};
use std::time::{Duration, Instant};

#[test]
fn real_phonemes_do_not_block_frontend_or_invalidate_speech() {
    let mut engine = prepare_and_check_ipa();
    let id = engine.request_phonemes("hola", deadline()).unwrap();
    let mut destination = [0; 16_384];
    let lexical_item = gather(&mut engine, id, &mut destination).unwrap();
    assert!(lexical_item > 0);
    let preceding = destination[..lexical_item].to_vec();
    let word_ipa = std::str::from_utf8(&preceding).unwrap();
    assert!(word_ipa.contains('_'));
    assert!(!word_ipa.is_ascii());

    let id = engine
        .request_phonemes("hola, mundo. otra oración.", deadline())
        .unwrap();
    wait_buffer_small(&mut engine, id);
    let phrase = gather(&mut engine, id, &mut destination).unwrap();
    assert!(phrase > lexical_item);
    assert!(std::str::from_utf8(&destination[..phrase]).is_ok());
    let id = engine.request_phonemes("hola", deadline()).unwrap();
    let again = gather(&mut engine, id, &mut destination).unwrap();
    assert_eq!(&destination[..again], preceding);

    check_edges_of_the_text(&mut engine);
    check_requests_behind_a_long_voice(&mut engine);

    // An already computed result also does not survive the external cut of its epoch.
    let id = engine
        .request_phonemes("resultado antiguo", deadline())
        .unwrap();
    wait_buffer_small(&mut engine, id);
    engine.control().cut_off().unwrap();
    assert!(matches!(
        engine.collect_phonemes(id, &mut destination),
        Err(ErrorPhonemes::CancelledItem)
    ));
    let id = engine.request_phonemes("hola", deadline()).unwrap();
    assert_eq!(
        gather(&mut engine, id, &mut destination).unwrap(),
        lexical_item
    );
    engine
        .launch("voz posterior a fonemas y cancelación", Priority::Interrupt)
        .unwrap();
    consume_speech(&mut engine);
    println!(
        "servicio fonemas comprobado palabra {lexical_item} frase {phrase}; reintento, vencimiento, cancelación y voz posterior"
    );
}

fn check_edges_of_the_text(engine: &mut Espeak) {
    let id = engine.request_phonemes("", deadline()).unwrap();
    assert_eq!(gather(engine, id, &mut []).unwrap(), 0);
    assert!(
        engine
            .request_phonemes("texto\0inválido", deadline())
            .is_err()
    );
    assert!(
        engine
            .request_phonemes(&"a".repeat(4097), deadline())
            .is_err()
    );
}

// The voice occupies the worker; the service is still queryable through control.
fn check_requests_behind_a_long_voice(engine: &mut Espeak) {
    let mut destination = [0; 16_384];
    begin_speech_long(engine);
    let id = engine
        .request_phonemes(
            "vencer en cola",
            Instant::now() + Duration::from_millis(100),
        )
        .unwrap();
    std::thread::sleep(Duration::from_millis(150));
    assert!(matches!(
        engine.collect_phonemes(id, &mut destination),
        Err(ErrorPhonemes::Expired)
    ));
    consume_speech(engine);

    begin_speech_long(engine);
    let id = engine
        .request_phonemes("cancelar en cola", deadline())
        .unwrap();
    engine.cancel_phonemes(id).unwrap();
    assert!(matches!(
        engine.collect_phonemes(id, &mut destination),
        Err(ErrorPhonemes::CancelledItem)
    ));
    consume_speech(engine);
}

fn prepare_and_check_ipa() -> Espeak {
    let preparation = PreparationEspeak::new().unwrap();
    let mut engine = Espeak::make(preparation, ConfigurationEspeak::default()).unwrap();
    engine.register_consumer(std::thread::current()).unwrap();
    // no notice of before is left
    std::thread::park_timeout(Duration::ZERO);
    let id = request_ipa_daniela(&mut engine, "Sí, no.", deadline()).unwrap();
    let mut output_result = [0; 16_384];
    let upper_bound = deadline();
    // the answer may already be there, and its notice has to come too
    std::thread::park_timeout(upper_bound.saturating_duration_since(Instant::now()));
    assert!(Instant::now() < upper_bound, "sin aviso de fonemas");
    let sequence_length = loop {
        match engine.collect_phonemes(id, &mut output_result).unwrap() {
            StatePhonemes::Ready { sequence_length } => break sequence_length,
            // only the notice of the worker ends this wait before its limit
            StatePhonemes::Pending => {
                let left = upper_bound.saturating_duration_since(Instant::now());
                std::thread::park_timeout(left);
                assert!(Instant::now() < upper_bound, "sin aviso de fonemas");
            }
        }
    };
    let ipa = std::str::from_utf8(&output_result[..sequence_length]).unwrap();
    assert!(ipa.contains(", ") && ipa.ends_with('.'));
    assert!(!ipa.contains('_'));
    engine
}

fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(10)
}

fn gather(
    engine: &mut Espeak,
    id: IdPhonemes,
    destination: &mut [u8],
) -> Result<usize, ErrorPhonemes> {
    let upper_bound = deadline();
    loop {
        assert!(Instant::now() < upper_bound, "sin respuesta de fonemas");
        match engine.collect_phonemes(id, destination)? {
            StatePhonemes::Pending => std::thread::sleep(Duration::from_millis(1)),
            StatePhonemes::Ready { sequence_length } => return Ok(sequence_length),
        }
    }
}

fn wait_buffer_small(engine: &mut Espeak, id: IdPhonemes) {
    let upper_bound = deadline();
    loop {
        assert!(Instant::now() < upper_bound);
        match engine.collect_phonemes(id, &mut []) {
            Ok(StatePhonemes::Pending) => std::thread::sleep(Duration::from_millis(1)),
            Err(ErrorPhonemes::BufferSmall { required_items }) if required_items > 0 => return,
            other_item => panic!("respuesta inesperada: {other_item:?}"),
        }
    }
}

fn begin_speech_long(engine: &mut Espeak) {
    engine.launch("esta frase prolongada mantiene ocupado el hilo de voz mientras se pide un servicio de fonemas independiente y el consumidor todavía no vacía el anillo de muestras", Priority::Interrupt).unwrap();
    let upper_bound = deadline();
    let mut samples = [0.0; 17];
    loop {
        assert!(Instant::now() < upper_bound);
        if engine.synthesize(&mut samples).unwrap().samples > 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn consume_speech(engine: &mut Espeak) {
    let upper_bound = deadline();
    let mut samples = [0.0; 137];
    let mut no_null = false;
    loop {
        assert!(Instant::now() < upper_bound);
        let audio_chunk = engine.synthesize(&mut samples).unwrap();
        no_null |= samples[..audio_chunk.samples].iter().any(|m| *m != 0.0);
        if audio_chunk.completed_record {
            assert!(no_null);
            return;
        }
        if audio_chunk.samples == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
