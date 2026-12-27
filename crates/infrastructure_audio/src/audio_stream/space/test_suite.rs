//! tests of the "waiting for space" flag and of the callback's wake-up.

#![allow(clippy::unwrap_used)]

use std::thread;
use std::time::{Duration, Instant};

use application_layer::AudioOutput;

use super::super::{ControlAudio, create_stream_audio};
use super::*;

/// short wait to check that there is no second `unpark` token.
const WITHOUT_NOTICE: Duration = Duration::from_millis(60);

/// `true` if the current thread returns from `park_timeout` without waiting for the deadline.
fn woke_without_wait() -> bool {
    let startup_state = Instant::now();
    thread::park_timeout(WITHOUT_NOTICE);
    startup_state.elapsed() < WITHOUT_NOTICE / 2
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
    processor.process_and_notify(&mut output_result);
    assert_eq!(output_result, [1., 2.]);
    assert!(!waiting(&control));
    assert!(woke_without_wait());
    processor.process_and_notify(&mut output_result);
    assert!(!woke_without_wait());
}

#[test]
fn callback_does_not_wake_without_flag() {
    let (_control, mut producer, mut processor) = scenario();
    assert_eq!(producer.author(&[1.]), Ok(1));
    let mut output_result = [0.; 2];
    processor.process_and_notify(&mut output_result);
    processor.process_and_notify(&mut output_result);
    assert!(!woke_without_wait());
}

#[test]
fn flag_clears_even_without_registered_thread() {
    let (control, mut producer, mut processor) = create_stream_audio::<2>(1).unwrap();
    producer
        .prepare_generation(&control.current_item().unwrap())
        .unwrap();
    assert_eq!(producer.author(&[1., 2., 3.]), Ok(2));
    processor.process_and_notify(&mut [0.; 2]);
    assert!(!waiting(&control));
    assert!(!woke_without_wait());
}
