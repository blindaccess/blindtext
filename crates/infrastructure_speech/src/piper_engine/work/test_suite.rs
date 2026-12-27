use super::blocks::write_segment;
use super::publishing::publish_failure;
use super::{ErrorPiperEngine, Order, StateThread};
use crate::piper::{AcceptancePcmPiper, SAMPLES_PER_FRAME};
use crate::piper_engine::IPA_MAX;
use crate::piper_engine::pcm::{BlockPcm, ReaderPcm, WriterPcm, create_pcm};
use crate::piper_engine::replacement::Replaced;
use concurrency::CounterGeneration;
use concurrency::MarkGeneration;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::time::{Duration, Instant};

/// What the thread shares with the reader, for an order that nobody has replaced.
#[derive(Default)]
struct Shared {
    replaced: Replaced,
    processed: AtomicU64,
    consumer: OnceLock<std::thread::Thread>,
    closed: AtomicBool,
}

impl Shared {
    fn state<'a>(
        &'a self,
        pcm: &'a mut WriterPcm,
        generations: &'a CounterGeneration,
    ) -> StateThread<'a> {
        StateThread {
            pcm,
            generations,
            replaced: &self.replaced,
            serving: 0,
            processed_item: &self.processed,
            consumer: &self.consumer,
            closed_item: &self.closed,
        }
    }
}

#[test]
#[allow(clippy::unwrap_used)]
fn reports_pending_pcm_only_for_current_generation() {
    let (mut producer, mut reader) = create_pcm().unwrap();
    let generations = CounterGeneration::new_item();
    let mark = generations.current_item();
    let shared = Shared::default();
    let mut current_status = shared.state(&mut producer, &generations);
    let mut startup_state = Some(1);
    let samples = [1.0; SAMPLES_PER_FRAME];
    assert_eq!(
        write_segment(
            &samples,
            &mut current_status,
            mark,
            1_000,
            &mut startup_state
        ),
        AcceptancePcmPiper::Queued {
            audio_pending: Duration::from_millis(256)
        }
    );
    assert_eq!(startup_state, None);
    assert_eq!(reader.read_from(&mut [0.0], mark).unwrap(), 1);
    assert_eq!(reader.take_start(), Some(1));
    assert_eq!(current_status.pcm.pending_items(mark), 255);

    let new_instance = generations.move_ahead().unwrap();
    assert_eq!(
        write_segment(
            &samples,
            &mut current_status,
            mark,
            1_000,
            &mut startup_state
        ),
        AcceptancePcmPiper::Denied
    );
    let mut startup_state = Some(1);
    assert_eq!(
        write_segment(
            &samples,
            &mut current_status,
            new_instance,
            1_000,
            &mut startup_state
        ),
        AcceptancePcmPiper::Queued {
            audio_pending: Duration::from_millis(256)
        }
    );
    assert_eq!(
        reader
            .read_from(&mut [0.0; SAMPLES_PER_FRAME], new_instance)
            .unwrap(),
        SAMPLES_PER_FRAME
    );
    assert_eq!(reader.take_start(), Some(1));
    assert_eq!(current_status.pcm.pending_items(new_instance), 0);
}

#[test]
fn borrows_maximum_text_and_order_until_its_terminator() {
    use super::{Order, text_c};
    use crate::piper_engine::TEXT_MAX;

    let mut order = Order::blank(1, CounterGeneration::new_item().current_item());
    order.length = TEXT_MAX;
    order.spoken_text[..TEXT_MAX].fill(b'a');
    assert_eq!(text_c(&order).unwrap().to_bytes(), &[b'a'; TEXT_MAX]);
    order.length = 2;
    order.spoken_text[2] = 0;
    assert_eq!(text_c(&order).unwrap().to_bytes(), b"aa");
}

#[test]
fn rejects_embedded_nul_and_missing_terminator() {
    use super::{Order, text_c};

    let mut order = Order::blank(1, CounterGeneration::new_item().current_item());
    order.length = 3;
    order.spoken_text[..3].copy_from_slice(b"a\0b");
    assert!(text_c(&order).is_err());
    order.spoken_text[..4].copy_from_slice(b"abcd");
    assert!(text_c(&order).is_err());
}

#[test]
fn ipa_limit_does_not_add_excess_clause() {
    use super::add_ipa;

    let mut ipa = "a".repeat(IPA_MAX - 2);
    assert!(add_ipa(&mut ipa, "é"));
    assert_eq!(ipa.len(), IPA_MAX);
    assert!(!add_ipa(&mut ipa, "a"));
    assert_eq!(ipa.len(), IPA_MAX);
}

#[test]
#[allow(clippy::unwrap_used)]
fn space_wait_failure_is_interrupted_by_cutoff() {
    for cancel in [false, true] {
        let (mut output_writer, mut reader) = create_pcm().unwrap();
        let generations = CounterGeneration::new_item();
        let mark = generations.current_item();
        let pictures = fill_ring(&mut output_writer, mark);
        let order = Order::blank(7, mark);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::scope(|context_extent| {
            context_extent.spawn(|| {
                let shared = Shared::default();
                let mut current_status = shared.state(&mut output_writer, &generations);
                publish_failure(&mut current_status, &order, ErrorPiperEngine::Model);
                tx.send(()).unwrap();
            });
            if !detect_wait(&reader) || rx.try_recv().is_ok() {
                generations.move_ahead().unwrap();
                panic!("el fallo no esperó espacio");
            }
            if cancel {
                let new_instance = generations.move_ahead().unwrap();
                rx.recv_timeout(Duration::from_secs(2)).unwrap();
                assert_eq!(reader.read_from(&mut [0.0], new_instance).unwrap(), 0);
            } else {
                let mut destination = vec![0.0; pictures * SAMPLES_PER_FRAME];
                assert_eq!(
                    reader.read_from(&mut destination, mark).unwrap(),
                    destination.len()
                );
                assert!(
                    destination
                        .iter()
                        .all(|demonstration| demonstration.to_bits() == 1.0_f32.to_bits())
                );
                rx.recv_timeout(Duration::from_secs(2)).unwrap();
                assert!(
                    matches!(reader.read_from(&mut [0.0], mark), Err(ErrorPiperEngine::AnnouncementFailed { id: 7, source_object }) if matches!(*source_object, ErrorPiperEngine::Model))
                );
            }
        });
    }
}

fn fill_ring(output_writer: &mut WriterPcm, mark: MarkGeneration) -> usize {
    let block_segment = BlockPcm {
        samples: [1.0; SAMPLES_PER_FRAME],
        mark,
        startup_state: None,
    };
    let mut pictures = 0;
    while output_writer.transmit_message(&block_segment).is_ok() {
        pictures += 1;
    }
    assert!(pictures > 0);
    pictures
}

fn detect_wait(reader: &ReaderPcm) -> bool {
    let upper_bound = Instant::now() + Duration::from_secs(2);
    while Instant::now() < upper_bound {
        if reader.writer_wait() {
            return true;
        }
        std::thread::yield_now();
    }
    false
}
