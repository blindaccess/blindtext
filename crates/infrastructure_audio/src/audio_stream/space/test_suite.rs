//! tests of the "waiting for space" flag and of the callback's wake-up.

#![allow(clippy::unwrap_used)]

use std::thread;
use std::time::{Duration, Instant};

use application_layer::AudioOutput;

use super::super::{ControlAudio, ErrorStreamAudio, create_stream_audio};
use super::*;

/// takes one block and counts the times that the callback notified the writer.
fn notices(processor: &mut ProcessorAudio<2>, output_result: &mut [f32]) -> u32 {
    let mut quantity = 0;
    processor.process_and(output_result, |_| quantity += 1);
    quantity
}

fn waiting(control: &ControlAudio) -> bool {
    control.0.space.waiting.load(Ordering::Relaxed)
}

/// a ring of one block of two samples, with the current thread registered.
fn scenario() -> (ControlAudio, ProducerAudio<2>, ProcessorAudio<2>) {
    let (control, mut producer, processor) = create_stream_audio::<2>(1).unwrap();
    producer
        .prepare_generation(&control.current_item().unwrap())
        .unwrap();
    (control, producer, processor.with_wake(thread::current()))
}

#[test]
fn flag_is_raised_when_write_is_incomplete() {
    let (control, mut producer, _processor) = scenario();
    assert_eq!(producer.author(&[1., 2.]), Ok(2));
    assert!(!waiting(&control));
    assert_eq!(producer.author(&[3.]), Ok(0));
    assert!(waiting(&control));
}

// With its whole lead ahead, the writer has to know that nobody takes it any more.
#[test]
fn a_consumer_that_left_is_noticed_with_the_lead_full() {
    let (control, producer, mut processor) = create_stream_audio::<2>(4).unwrap();
    let mut producer = producer.with_lead_maximum(2).unwrap();
    producer
        .prepare_generation(&control.current_item().unwrap())
        .unwrap();
    assert!(!producer.is_ahead());
    assert_eq!(producer.author(&[1.]), Ok(1));
    assert_eq!(producer.author(&[2.]), Ok(0));
    assert!(producer.is_ahead());
    processor.process_and_notify(&mut [0.; 2]);
    assert!(!producer.is_ahead());
    assert_eq!(producer.author(&[2.]), Ok(1));
    drop(processor);
    let outcome = producer.author(&[3.]);
    assert_eq!(outcome, Err(ErrorStreamAudio::ConsumerDisconnected));
}

#[test]
fn fitting_write_does_not_raise_flag() {
    let (control, mut producer, _processor) = scenario();
    assert_eq!(producer.author(&[1.]), Ok(1));
    assert!(!waiting(&control));
}

#[test]
fn callback_clears_flag_and_wakes_once() {
    let (control, mut producer, mut processor) = scenario();
    assert_eq!(producer.author(&[1., 2., 3.]), Ok(2));
    assert!(waiting(&control));
    let mut output_result = [0.; 2];
    assert_eq!(notices(&mut processor, &mut output_result), 1);
    assert_eq!(output_result, [1., 2.]);
    assert!(!waiting(&control));
    assert_eq!(notices(&mut processor, &mut output_result), 0);
}

// The writer that sleeps is the one that wakes up, without waiting for its limit.
#[test]
fn the_notice_reaches_the_registered_thread() {
    const LIMIT: Duration = Duration::from_secs(20);
    let (_control, mut producer, mut processor) = scenario();
    assert_eq!(producer.author(&[1., 2., 3.]), Ok(2));
    let start = Instant::now();
    thread::spawn(move || processor.process_and_notify(&mut [0.; 2]));
    while producer.author(&[3.]) == Ok(0) {
        assert!(start.elapsed() < LIMIT);
        thread::park_timeout(LIMIT);
    }
    assert!(start.elapsed() < LIMIT);
}

#[test]
fn callback_does_not_wake_without_flag() {
    let (_control, mut producer, mut processor) = scenario();
    assert_eq!(producer.author(&[1.]), Ok(1));
    let mut output_result = [0.; 2];
    assert_eq!(notices(&mut processor, &mut output_result), 0);
    assert_eq!(notices(&mut processor, &mut output_result), 0);
}

#[test]
fn flag_clears_even_without_registered_thread() {
    let (control, mut producer, mut processor) = create_stream_audio::<2>(1).unwrap();
    producer
        .prepare_generation(&control.current_item().unwrap())
        .unwrap();
    assert_eq!(producer.author(&[1., 2., 3.]), Ok(2));
    assert_eq!(notices(&mut processor, &mut [0.; 2]), 0);
    assert!(!waiting(&control));
}
