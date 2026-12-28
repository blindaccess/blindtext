//! measures reserves of the voice input and confirms real synthesis outside the measurement.

#![cfg(target_os = "linux")]
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)] // los errores de la prueba deben fallar con su causa.

use application_layer::{AudioOutput, SpeechEngine};
use domain::PolicyCutoffKeyboard;
use domain::Priority;
use ffi_espeak::PreparationEspeak;
use ffi_linux::{AllocatorCounter, count_reservations};
use infrastructure_audio::{ErrorStreamAudio, create_stream_audio};
use infrastructure_speech::{ConfigurationEspeak, ErrorEngineSpeech, Espeak, SettingEspeak};
use infrastructure_wayland::{input_cutoff::cut_per_event, keyboard::EventKeyboard};
use std::hint::black_box;
use std::time::{Duration, Instant};

#[global_allocator]
static ALLOCATOR: AllocatorCounter = AllocatorCounter;

#[test]
fn speech_input_synthesizes_accepted_announcement_without_reserving() {
    let preparation = PreparationEspeak::new_instance().unwrap();
    let mut voice = Espeak::make(preparation, ConfigurationEspeak::default()).unwrap();
    assert!(voice.frequency() > 0);

    let text_with_nul = String::from("este texto se rechaza\0");
    let mut destination = [0.0_f32; 256];
    let (_, control) = count_reservations(|| black_box(vec![0_u8; 4096]));
    assert!(control > 0);

    let settings = [
        SettingEspeak::speed(175).unwrap(),
        SettingEspeak::tone(50).unwrap(),
        SettingEspeak::volume(100).unwrap(),
    ];
    let mut submissions = [0_u64; 3];
    let (correct, reservations) = count_reservations(|| {
        let mut correct = true;
        for (submission, setting) in submissions.iter_mut().zip(settings) {
            match voice.adjust(setting) {
                Ok(approved_item) => *submission = approved_item,
                Err(_) => correct = false,
            }
        }
        correct &= voice.launch("hola", Priority::Enqueue).is_ok();
        correct &= voice.cancel().is_ok();
        correct &= voice.cancel().is_ok();
        correct &= voice.launch("nuevo anuncio", Priority::Interrupt).is_ok();
        correct &= matches!(
            voice.launch(&text_with_nul, Priority::Interrupt),
            Err(ErrorEngineSpeech::TextWithNul)
        );
        correct &= voice.synthesize(black_box(&mut destination)).is_ok();
        black_box(&destination);
        correct
    });
    assert!(correct, "falló una operación de entrada de voz");
    assert_eq!(reservations, 0, "la entrada de voz reservó memoria");

    consume_announcement(&mut voice, &mut destination);
    for submission in submissions {
        let (applied_item, reservations) = count_reservations(|| voice.setting_applied(submission));
        assert!(applied_item.unwrap());
        assert_eq!(reservations, 0, "la consulta de ajuste reservo memoria");
    }
    check_keys_without_reservations(&mut voice, &mut destination);
    check_cutoff_shared(&mut voice, &mut destination);
    // the engine is destroyed outside the measurement and joins its voice thread.
}

fn check_keys_without_reservations(voice: &mut Espeak, destination: &mut [f32]) {
    let (correct, reservations) = count_reservations(|| {
        let mut correct = voice.start_key("a", Priority::Enqueue).is_ok();
        correct &= voice.cancel().is_ok();
        correct &= voice.start_key("Return", Priority::Interrupt).is_ok();
        correct &= matches!(
            voice.start_key("", Priority::Interrupt),
            Err(ErrorEngineSpeech::NameKeyEmpty)
        );
        correct &= matches!(
            voice.start_key("a\0b", Priority::Interrupt),
            Err(ErrorEngineSpeech::TextWithNul)
        );
        correct
    });
    assert!(
        correct,
        "falló admisión de tecla o rechazo de nombre inválido"
    );
    assert_eq!(reservations, 0, "la entrada de tecla reservó memoria");
    consume_announcement(voice, destination);
    voice
        .launch("texto recuperado tras tecla", Priority::Enqueue)
        .unwrap();
    consume_announcement(voice, destination);
}

fn check_cutoff_shared(voice: &mut Espeak, destination: &mut [f32]) {
    let control_speech = voice.control();
    let (control_audio, mut producer, mut processor) = create_stream_audio::<4>(2).unwrap();
    let mark_previous = control_audio.current_item().unwrap();
    producer.prepare_generation(&mark_previous).unwrap();
    producer.author(&[0.5, 0.25]).unwrap();
    voice
        .launch("anterior al corte de teclado", Priority::Enqueue)
        .unwrap();
    let input_event = EventKeyboard {
        released_resource: false,
        symbol: 0xFFE3,
        current_status: 0,
        unichar: 0,
        source_code: 37,
    };
    let (delivered_value, reservations) = count_reservations(|| {
        cut_per_event(
            input_event,
            PolicyCutoffKeyboard::OnlyControl,
            &control_speech,
            &control_audio,
        )
    });
    assert_eq!(
        reservations, 0,
        "el corte compartido de teclado reservo memoria"
    );
    assert_eq!(delivered_value.input_event, input_event);
    assert_eq!(delivered_value.result_cutoff, Some(Ok(())));
    assert_eq!(
        producer.author(&[1.0]),
        Err(ErrorStreamAudio::GenerationObsolete)
    );
    assert_eq!(
        producer.prepare_generation(&mark_previous),
        Err(ErrorStreamAudio::GenerationObsolete)
    );
    let mut output_result = [9.0; 4];
    assert_eq!(
        processor
            .execute_processing(&mut output_result)
            .dropped_items,
        2
    );
    assert_eq!(output_result, [0.0; 4]);
    check_silence(voice, destination);
    voice
        .launch("anuncio nuevo despues del teclado", Priority::Removal)
        .unwrap();
    consume_announcement(voice, destination);
}

// The cut order ends without sound before the next one.
fn check_silence(voice: &mut Espeak, destination: &mut [f32]) {
    let limit = Instant::now() + Duration::from_secs(5);
    loop {
        assert!(Instant::now() < limit, "the cut has no end");
        let chunk = voice.synthesize(destination).unwrap();
        assert_eq!(chunk.samples, 0);
        if chunk.completed_record {
            break;
        }
        std::thread::park_timeout(Duration::from_millis(1));
    }
}

fn consume_announcement(voice: &mut Espeak, destination: &mut [f32]) {
    let upper_bound = Instant::now() + Duration::from_secs(5);
    let mut samples_totals = 0_usize;
    let mut there_was_sample_no_null = false;
    loop {
        assert!(
            Instant::now() < upper_bound,
            "la síntesis real no terminó a tiempo"
        );
        let audio_chunk = voice.synthesize(destination).unwrap();
        assert!(audio_chunk.samples <= destination.len());
        samples_totals = samples_totals.saturating_add(audio_chunk.samples);
        there_was_sample_no_null |= destination[..audio_chunk.samples]
            .iter()
            .any(|demonstration| *demonstration != 0.0);
        if audio_chunk.completed_record {
            break;
        }
        if audio_chunk.samples == 0 {
            std::thread::park_timeout(Duration::from_millis(1));
        }
    }
    assert!(samples_totals > 0, "la síntesis no produjo muestras");
    assert!(there_was_sample_no_null, "la síntesis solo produjo ceros");
}
