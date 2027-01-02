use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use application_layer::SpeechEngine;
use concurrency::{Consumer, CounterGeneration, Reading, create_ring};
use domain::Priority;

use super::work::CACHED_TEXT_MAX;
use super::{ErrorPiperEngine, ModeInput, Order, Piper, TEXT_MAX, control, pcm, progress};

fn engine() -> (Piper, Consumer<Order>, pcm::WriterPcm) {
    let (engine, receiver, _, output_writer) = engine_with_hints();
    (engine, receiver, output_writer)
}

fn engine_with_hints() -> (Piper, Consumer<Order>, Consumer<Order>, pcm::WriterPcm) {
    let (hint_orders, hints_receiver) = create_ring(2).unwrap();
    let (orders, receiver) = create_ring(2).unwrap();
    let (output_writer, pcm) = pcm::create_pcm().unwrap();
    let generations = Arc::new(CounterGeneration::new());
    let mark_audio = generations.current();
    (
        Piper {
            orders,
            hint_orders,
            hints: Arc::new(CounterGeneration::new()),
            operation_mode: ModeInput::TextContent,
            pcm,
            generations,
            canceller: Arc::new(control::Cancellers::default()),
            processed_item: Arc::new(AtomicU64::new(0)),
            closed_item: Arc::new(AtomicBool::new(false)),
            consumer: Arc::new(OnceLock::new()),
            mark_audio,
            last_entry: 0,
            last_mark: mark_audio,
            first_entry: 0,
            progress: progress::WorkerProgress::new(),
            threadlet: None,
            lever: None,
            frequency: 22050,
        },
        receiver,
        hints_receiver,
        output_writer,
    )
}

fn receive(receiver: &mut Consumer<Order>) -> Order {
    match receiver.receive() {
        Reading::Element(order) => order,
        _ => panic!("falta orden"),
    }
}

#[test]
fn rejection_preserves_identity_and_activity() {
    let (mut engine, mut receiver, _writer) = engine();
    engine.launch("uno", Priority::Enqueue).unwrap();
    engine.launch("dos", Priority::Enqueue).unwrap();
    assert!(matches!(
        engine.launch("tres", Priority::Enqueue),
        Err(ErrorPiperEngine::QueueFull)
    ));
    assert!(matches!(
        engine.launch(&"x".repeat(TEXT_MAX + 1), Priority::Enqueue),
        Err(ErrorPiperEngine::TextContent)
    ));
    assert_eq!(engine.last_order(), 2);
    let first_entry = receive(&mut receiver);
    engine
        .processed_item
        .store(first_entry.id, Ordering::Release);
    assert!(!engine.without_activity());
    let second_entry = receive(&mut receiver);
    engine
        .processed_item
        .store(second_entry.id, Ordering::Release);
    assert!(engine.without_activity());
    engine.launch("tres", Priority::Enqueue).unwrap();
    assert_eq!(engine.last_order(), 3);
}

#[test]
fn prior_cutoff_and_completion_do_not_hide_new_command() {
    let (mut engine, mut receiver, _writer) = engine();
    engine.launch("anterior", Priority::Enqueue).unwrap();
    let previous = receive(&mut receiver);
    engine.control().cut_off().unwrap();
    assert!(engine.without_activity());
    engine.launch("nueva", Priority::Enqueue).unwrap();
    engine.processed_item.store(previous.id, Ordering::Release);
    assert!(!engine.without_activity());
    let new_instance = receive(&mut receiver);
    engine
        .processed_item
        .store(new_instance.id, Ordering::Release);
    assert!(engine.without_activity());
}

// Several notices come while nobody reads, and each one sets aside the failures that it finds. The first
// phrase with audio is still the one that stays.
#[test]
fn many_notices_over_many_failures_keep_the_first_phrase() {
    let (mut engine, mut receiver, mut output_writer) = engine();
    let fail = |engine: &mut Piper, receiver: &mut _, writer: &mut pcm::WriterPcm, id| {
        let error = ErrorPiperEngine::AnnouncementFailed {
            id,
            source_object: Box::new(ErrorPiperEngine::WithoutPcm),
        };
        let mark = receive(receiver).mark;
        engine.processed_item.store(id, Ordering::Release);
        assert!(
            writer
                .send_failure(pcm::MessagePcm::Failure { mark, error })
                .is_ok()
        );
    };
    for id in 1..=256 {
        engine.launch("uno", Priority::Enqueue).unwrap();
        fail(&mut engine, &mut receiver, &mut output_writer, id);
    }
    engine.launch("aviso", Priority::Replace).unwrap();
    fail(&mut engine, &mut receiver, &mut output_writer, 257);
    engine.launch("dos", Priority::Enqueue).unwrap();
    let block_segment = pcm::BlockPcm {
        samples: [1.0; crate::piper::SAMPLES_PER_FRAME],
        mark: receive(&mut receiver).mark,
        startup_state: Some(258),
    };
    output_writer.transmit_message(&block_segment).unwrap();
    engine.processed_item.store(258, Ordering::Release);
    engine.launch("otro aviso", Priority::Replace).unwrap();
    let mut pcm = [0.0; crate::piper::SAMPLES_PER_FRAME];
    for expected in 1..=257 {
        assert!(matches!(
            engine.synthesize(&mut pcm),
            Err(ErrorPiperEngine::AnnouncementFailed { id, .. }) if id == expected
        ));
    }
    assert_eq!(engine.synthesize(&mut pcm).unwrap().samples, pcm.len());
}

// Nobody reads, and each notice fails. Once too many of them wait, another one is refused and changes
// nothing, and the ones that were taken are told once.
#[test]
fn the_failures_that_wait_have_a_limit() {
    let (mut engine, mut receiver, mut output_writer) = engine();
    let mut taken = 0;
    let refused = loop {
        if let Err(error) = engine.launch("aviso", Priority::Replace) {
            break error;
        }
        taken += 1;
        let error = ErrorPiperEngine::AnnouncementFailed {
            id: taken,
            source_object: Box::new(ErrorPiperEngine::WithoutPcm),
        };
        let mark = receive(&mut receiver).mark;
        engine.processed_item.store(taken, Ordering::Release);
        let failure = pcm::MessagePcm::Failure { mark, error };
        assert!(output_writer.send_failure(failure).is_ok());
        assert!(taken < 10_000, "the failures have no limit");
    };
    assert!(matches!(refused, ErrorPiperEngine::QueueFull));
    let mut pcm = [0.0; crate::piper::SAMPLES_PER_FRAME];
    let mut told = Vec::new();
    while let Err(ErrorPiperEngine::AnnouncementFailed { id, .. }) = engine.synthesize(&mut pcm) {
        told.push(id);
    }
    assert!(told.is_sorted() && told.last() == Some(&taken));
    assert!(engine.launch("otro", Priority::Replace).is_ok());
}

// The phrase that was about to sound stays when a notice comes, although a failure is before it.
#[test]
fn a_failure_does_not_take_the_place_of_the_next_phrase() {
    for failures in [1, 9, 65] {
        let (mut engine, mut receiver, mut output_writer) = engine();
        for id in 1..=failures {
            engine.launch("uno", Priority::Enqueue).unwrap();
            let error = ErrorPiperEngine::AnnouncementFailed {
                id,
                source_object: Box::new(ErrorPiperEngine::WithoutPcm),
            };
            let mark = receive(&mut receiver).mark;
            engine.processed_item.store(id, Ordering::Release);
            let failure = pcm::MessagePcm::Failure { mark, error };
            assert!(output_writer.send_failure(failure).is_ok());
        }
        engine.launch("dos", Priority::Enqueue).unwrap();
        let block_segment = pcm::BlockPcm {
            samples: [1.0; crate::piper::SAMPLES_PER_FRAME],
            mark: receive(&mut receiver).mark,
            startup_state: Some(failures + 1),
        };
        output_writer.transmit_message(&block_segment).unwrap();
        // the worker has finished the phrase, and nobody has heard it yet
        engine.processed_item.store(failures + 1, Ordering::Release);
        engine.launch("aviso", Priority::Replace).unwrap();
        let mut pcm = [0.0; crate::piper::SAMPLES_PER_FRAME];
        for expected in 1..=failures {
            assert!(matches!(
                engine.synthesize(&mut pcm),
                Err(ErrorPiperEngine::AnnouncementFailed { id, .. }) if id == expected
            ));
        }
        assert_eq!(engine.synthesize(&mut pcm).unwrap().samples, pcm.len());
    }
}

#[test]
fn partial_pcm_keeps_activity_and_cutoff_does_not_revive_it() {
    let (mut engine, mut receiver, mut output_writer) = engine();
    engine.launch("uno", Priority::Enqueue).unwrap();
    let order = receive(&mut receiver);
    let block_segment = pcm::BlockPcm {
        samples: [1.0; crate::piper::SAMPLES_PER_FRAME],
        mark: order.mark,
        startup_state: Some(1),
    };
    output_writer.transmit_message(&block_segment).unwrap();
    engine.processed_item.store(order.id, Ordering::Release);
    assert!(!engine.without_activity());
    let mut half = [0.0; crate::piper::SAMPLES_PER_FRAME / 2];
    let first_element = engine.synthesize(&mut half).unwrap();
    assert_eq!(first_element.samples, half.len());
    assert!(!first_element.completed_record);
    assert!(!engine.without_activity());
    let second_item = engine.synthesize(&mut half).unwrap();
    assert_eq!(second_item.samples, half.len());
    assert!(!second_item.completed_record);
    assert!(engine.without_activity());
    assert!(engine.synthesize(&mut half).unwrap().completed_record);
    output_writer.transmit_message(&block_segment).unwrap();
    engine.control().cut_off().unwrap();
    assert!(engine.without_activity());
    assert!(engine.synthesize(&mut half).unwrap().completed_record);
    assert!(engine.without_activity());
}

#[test]
fn adapted_ipa_preserves_order_and_rejections_use_no_identity() {
    let (mut engine, mut receiver, _writer) = engine();
    engine.operation_mode = ModeInput::IpaAdapted;
    assert!(matches!(
        engine.launch("hola", Priority::Enqueue),
        Err(ErrorPiperEngine::ModeIncompatible)
    ));
    engine
        .start_ipa_adapted("ˈola, ", Priority::Enqueue)
        .unwrap();
    engine
        .start_ipa_adapted(&"a".repeat(super::IPA_MAX), Priority::Enqueue)
        .unwrap();
    assert!(matches!(
        engine.start_ipa_adapted("más", Priority::Enqueue),
        Err(ErrorPiperEngine::QueueFull)
    ));
    assert!(matches!(
        engine.start_ipa_adapted(&"a".repeat(super::IPA_MAX + 1), Priority::Enqueue),
        Err(ErrorPiperEngine::TextContent)
    ));
    assert!(matches!(
        engine.start_ipa_adapted("nul\0", Priority::Enqueue),
        Err(ErrorPiperEngine::TextContent)
    ));
    assert_eq!(engine.last_order(), 2);
    let first_element = receive(&mut receiver);
    let second_item = receive(&mut receiver);
    assert_eq!(first_element.id, 1);
    assert_eq!(
        &first_element.text[..first_element.length],
        "ˈola, ".as_bytes()
    );
    assert_eq!(second_item.id, 2);
    assert_eq!(second_item.length, super::IPA_MAX);
    engine.start_ipa_adapted("a", Priority::Enqueue).unwrap();
    assert_eq!(engine.last_order(), 3);
}

#[test]
fn text_engine_rejects_ipa_without_consuming_identity() {
    let (mut engine, _receiver, _writer) = engine();
    assert!(matches!(
        engine.start_ipa_adapted("a", Priority::Enqueue),
        Err(ErrorPiperEngine::ModeIncompatible)
    ));
    assert_eq!(engine.last_order(), 0);
    engine.launch("hola", Priority::Enqueue).unwrap();
    assert_eq!(engine.last_order(), 1);
}

// Write one block of an order as the thread that speaks does.
fn block(order: &Order, value: f32) -> pcm::BlockPcm {
    pcm::BlockPcm {
        samples: [value; crate::piper::SAMPLES_PER_FRAME],
        mark: order.mark,
        startup_state: Some(order.id),
    }
}

// The notice sounds right after the phrase in progress, although the next one was ready.
#[test]
fn a_notice_takes_the_place_of_the_phrases_that_wait() {
    let (mut engine, mut receiver, mut writer) = engine();
    let mut frame = [0.0; crate::piper::SAMPLES_PER_FRAME];
    engine.launch("suena", Priority::Enqueue).unwrap();
    engine.launch("espera", Priority::Enqueue).unwrap();
    for value in [1.0, 2.0] {
        let order = receive(&mut receiver);
        writer.transmit_message(&block(&order, value)).unwrap();
        engine.processed_item.store(order.id, Ordering::Release);
    }
    let mut half = [0.0; crate::piper::SAMPLES_PER_FRAME / 2];
    assert_eq!(engine.synthesize(&mut half).unwrap().samples, half.len());
    engine.launch("ventana", Priority::Replace).unwrap();
    let notice = receive(&mut receiver);
    writer.transmit_message(&block(&notice, 3.0)).unwrap();
    engine.processed_item.store(notice.id, Ordering::Release);
    assert_eq!(
        engine.synthesize_per_order(&mut frame).unwrap().samples,
        half.len()
    );
    assert!(
        frame[..half.len()]
            .iter()
            .all(|sample| sample.to_bits() == 1.0_f32.to_bits())
    );
    assert_eq!(
        engine.synthesize_per_order(&mut frame).unwrap().samples,
        frame.len()
    );
    assert!(
        frame
            .iter()
            .all(|sample| sample.to_bits() == 3.0_f32.to_bits())
    );
    assert_eq!(engine.take_start_order(), Some(3));
    assert!(engine.without_activity());
}

// Before anything sounds the first phrase stays, and a second notice also leaves out the first one.
#[test]
fn the_first_phrase_is_kept_until_it_sounds() {
    let (mut engine, mut receiver, _writer) = engine();
    let mut take = |engine: &Piper| {
        let order = receive(&mut receiver);
        (order.id, engine.pcm.replaced.drops(order.id))
    };
    engine.launch("uno", Priority::Enqueue).unwrap();
    engine.launch("dos", Priority::Enqueue).unwrap();
    assert_eq!(take(&engine), (1, false));
    engine.launch("ventana", Priority::Replace).unwrap();
    assert_eq!(take(&engine), (2, true));
    engine.launch("otra", Priority::Replace).unwrap();
    assert_eq!(take(&engine), (3, true));
    assert_eq!(take(&engine), (4, false));
    // A cut forgets everything, and the notice after it stays.
    engine.control().cut_off().unwrap();
    engine.launch("nueva", Priority::Replace).unwrap();
    assert_eq!(take(&engine), (5, false));
}

#[test]
fn real_work_drops_the_phrase_in_advance() {
    let (mut engine, _receiver, mut hints, _writer) = engine_with_hints();
    engine.anticipate("línea siguiente");
    let hint = receive(&mut hints);
    assert!(hint.silent && engine.hints.is_current_item(hint.mark));
    // It is not an order: the reader still counts as idle.
    assert_eq!(engine.last_order(), 0);
    assert!(engine.without_activity());

    // An order that only waits its turn also goes first.
    engine.launch("orden", Priority::Enqueue).unwrap();
    assert!(!engine.hints.is_current_item(hint.mark));

    engine.anticipate("otra línea");
    let hint = receive(&mut hints);
    engine.control().cut_off().unwrap();
    assert!(!engine.hints.is_current_item(hint.mark));
}

#[test]
fn unusable_phrases_in_advance_are_ignored() {
    let (mut engine, _receiver, mut hints, _writer) = engine_with_hints();
    engine.anticipate("a\0b");
    engine.anticipate(&"x".repeat(CACHED_TEXT_MAX + 1));
    assert!(matches!(hints.receive(), Reading::Blank));
    for text in ["uno", "dos", "tres"] {
        engine.anticipate(text);
    }
    assert_eq!(engine.last_order(), 0);
}
