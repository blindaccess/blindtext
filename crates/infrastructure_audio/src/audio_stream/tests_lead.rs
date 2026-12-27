//! tests of the producer's maximum lead and of the cut in the same audio cycle.

#![allow(clippy::unwrap_used)]

use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use super::*;

/// a stream of blocks of `N` samples, with the initial generation prepared.
fn audio_stream<const N: usize>(
    blocks: usize,
    lead: usize,
) -> (ControlAudio, ProducerAudio<N>, ProcessorAudio<N>) {
    let (control, producer, processor) = create_stream_audio::<N>(blocks).unwrap();
    let mut producer = producer.with_lead_maximum(lead).unwrap();
    producer
        .prepare_generation(&control.current_item().unwrap())
        .unwrap();
    (control, producer, processor)
}

fn incoming(control: &ControlAudio) -> u64 {
    control.0.incoming.load(Ordering::Relaxed)
}

#[test]
fn null_lead_is_an_error() {
    let (_control, producer, _processor) = create_stream_audio::<2>(4).unwrap();
    assert!(matches!(
        producer.with_lead_maximum(0),
        Err(ErrorStreamAudio::LeadInvalid)
    ));
}

#[test]
fn producer_never_exceeds_lead_even_when_ring_has_space() {
    let (control, mut producer, mut processor) = audio_stream::<2>(16, 6);
    assert_eq!(producer.author(&[1.; 10]), Ok(6));
    assert!(control.0.space.waiting());
    assert_eq!(producer.author(&[2.]), Ok(0));
    let mut output_result = [0.; 2];
    assert_eq!(
        processor
            .execute_processing(&mut output_result)
            .copied_items,
        2
    );
    assert_eq!(incoming(&control), 1);
    assert_eq!(producer.author(&[3.; 4]), Ok(2));
    assert_eq!(producer.author(&[3.]), Ok(0));
}

#[test]
fn lead_is_rounded_to_whole_blocks() {
    let (_control, mut producer, _processor) = audio_stream::<4>(16, 5);
    assert_eq!(producer.author(&[1.; 20]), Ok(8));
}

#[test]
fn preparing_same_generation_does_not_reset_count() {
    let (control, mut producer, _processor) = audio_stream::<2>(16, 4);
    assert_eq!(producer.author(&[1.; 4]), Ok(4));
    producer
        .prepare_generation(&control.current_item().unwrap())
        .unwrap();
    assert_eq!(producer.author(&[1.; 2]), Ok(0));
}

#[test]
fn without_configured_lead_only_ring_limit_applies() {
    let (control, mut producer, _processor) = create_stream_audio::<2>(4).unwrap();
    producer
        .prepare_generation(&control.current_item().unwrap())
        .unwrap();
    assert_eq!(producer.author(&[1.; 20]), Ok(8));
}

/// after a cut, the new phrase gets in even if the ring keeps the old one, and the first callback
/// discards the obsolete and copies the new without a silent cycle between the two.
#[test]
fn new_phrase_is_queued_after_cutoff_and_plays_on_first_callback() {
    let (control, mut producer, mut processor) = audio_stream::<2>(8, 8);
    assert_eq!(producer.author(&[1.; 20]), Ok(8));
    assert_eq!(producer.author(&[1.]), Ok(0));
    let new_instance = control.cut_off().unwrap();
    producer.prepare_generation(&new_instance).unwrap();
    assert_eq!(producer.author(&[2.; 20]), Ok(8));
    let mut output_result = [9.; 12];
    let summary = processor.execute_processing(&mut output_result);
    assert_eq!(summary.dropped_items, 8);
    assert_eq!(summary.copied_items, 8);
    assert_eq!(output_result[..8], [2.; 8]);
    assert_eq!(output_result[8..], [0.; 4]);
    assert_eq!(incoming(&control), 8);
}

#[test]
fn full_stale_ring_waits_for_callback_as_before() {
    let (control, mut producer, mut processor) = audio_stream::<2>(4, 8);
    assert_eq!(producer.author(&[1.; 20]), Ok(8));
    let new_instance = control.cut_off().unwrap();
    producer.prepare_generation(&new_instance).unwrap();
    assert_eq!(producer.author(&[2.; 4]), Ok(0));
    assert!(control.0.space.waiting());
    let mut output_result = [0.; 4];
    let summary = processor.execute_processing(&mut output_result);
    assert_eq!((summary.dropped_items, summary.copied_items), (8, 0));
    assert_eq!(producer.author(&[2.; 4]), Ok(4));
}

/// the cut in the middle of an audible sample: the tail of the old voice comes out without a gap
/// and the new voice enters right after, all in the same callback.
#[test]
fn fade_joins_old_and_new_speech_in_same_callback() {
    let (control, producer, processor) = create_stream_audio::<4>(32).unwrap();
    let mut producer = producer.with_lead_maximum(64).unwrap();
    let mut processor = processor.with_fade_cutoff(4).unwrap();
    producer
        .prepare_generation(&control.current_item().unwrap())
        .unwrap();
    assert_eq!(producer.author(&[1.; 32]), Ok(32));
    let mut audible = [0.; 8];
    assert_eq!(processor.execute_processing(&mut audible).copied_items, 8);
    assert_eq!(audible, [1.; 8]);
    let new_instance = control.cut_off().unwrap();
    producer.prepare_generation(&new_instance).unwrap();
    assert_eq!(producer.author(&[2.; 32]), Ok(32));
    let mut output_result = [9.; 16];
    let summary = processor.execute_processing(&mut output_result);
    assert_eq!(summary.dropped_items, 24);
    assert_eq!(summary.copied_items, 12);
    assert!(
        output_result[0] > 0.0 && output_result[0] <= 1.0,
        "{output_result:?}"
    );
    assert!(
        output_result[..4]
            .windows(2)
            .all(|couple| couple[1] <= couple[0])
    );
    // the zero crossing of the tail with the input lasts a couple of samples, never a whole cycle
    assert!(
        output_result
            .windows(3)
            .all(|three| three.iter().any(|m| *m != 0.0))
    );
    assert!(
        output_result[4..]
            .windows(2)
            .all(|couple| couple[1] >= couple[0])
    );
    assert!((output_result[15] - 2.0).abs() < f32::EPSILON);
}

#[test]
fn two_threads_neither_lose_nor_reorder_lead_samples() {
    const TOTAL: usize = 50_000;
    let (control, mut producer, mut processor) = audio_stream::<8>(16, 24);
    let deadline = Instant::now() + Duration::from_secs(20);
    let threadlet = thread::spawn(move || {
        let mut following = 0_usize;
        while following < TOTAL {
            assert!(Instant::now() < deadline, "written {following}");
            let end_point = (following + 96).min(TOTAL);
            #[allow(clippy::cast_precision_loss)]
            let verification_batch: Vec<f32> = (following..end_point)
                .map(|input_value| input_value as f32)
                .collect();
            let accepted_items = producer.author(&verification_batch).unwrap();
            following += accepted_items;
            if accepted_items == 0 {
                thread::yield_now();
            }
        }
    });
    let mut anticipated = 0_usize;
    let mut output_result = [0.; 20];
    while anticipated < TOTAL {
        // The end is looked at first, so what the other thread left before it is still read.
        let is_over = threadlet.is_finished();
        let summary = processor.execute_processing(&mut output_result);
        assert!(summary.copied_items > 0 || !is_over, "read {anticipated}");
        assert!(Instant::now() < deadline, "read {anticipated}");
        for demonstration in &output_result[..summary.copied_items] {
            #[allow(clippy::cast_precision_loss)]
            let input_value = anticipated as f32;
            assert!((demonstration - input_value).abs() < f32::EPSILON);
            anticipated += 1;
        }
        thread::yield_now();
    }
    threadlet.join().unwrap();
    assert_eq!(incoming(&control), (TOTAL / 8) as u64);
}
