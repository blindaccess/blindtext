#![cfg(test)]
#![allow(clippy::unwrap_used)]

use super::*;

fn prepare_receiver() -> (Recipient, ProducerAudio<64>) {
    let (control, mut producer, processor) = create_stream_audio::<64>(128).unwrap();
    producer
        .prepare_generation(&control.current_item().unwrap())
        .unwrap();
    let receiver = Recipient {
        processor,
        current_status: Arc::new(State::new_item()),
    };
    (receiver, producer)
}

#[test]
fn copied_zero_is_neither_first_pcm_nor_drain_barrier() {
    let (mut receiver, mut producer) = prepare_receiver();
    receiver.current_status.active.store(1, Ordering::Release);
    assert_eq!(producer.author(&[0.0, 0.0]).unwrap(), 2);
    let mut output_result = [0.0; 16];
    receiver.execute_processing(&mut output_result);
    assert_eq!(
        receiver
            .current_status
            .first_sequence
            .load(Ordering::Acquire),
        0
    );
    assert_eq!(receiver.current_status.quiet.load(Ordering::Acquire), 0);
    receiver.execute_processing(&mut output_result);
    assert!(receiver.current_status.quiet.load(Ordering::Acquire) > 0);
    assert!(
        !receiver
            .current_status
            .invalid_value
            .load(Ordering::Acquire)
    );
}

#[test]
fn second_block_does_not_replace_first_observation() {
    let (mut receiver, mut producer) = prepare_receiver();
    receiver.current_status.active.store(7, Ordering::Release);
    let mut output_result = [0.0; 16];
    assert_eq!(producer.author(&[0.25]).unwrap(), 1);
    receiver.execute_processing(&mut output_result);
    let first_entry = receiver.current_status.first_ns.load(Ordering::Acquire);
    assert_eq!(
        receiver
            .current_status
            .first_sequence
            .load(Ordering::Acquire),
        7
    );
    assert_eq!(producer.author(&[0.5]).unwrap(), 1);
    receiver.execute_processing(&mut output_result);
    assert_eq!(
        receiver.current_status.first_ns.load(Ordering::Acquire),
        first_entry
    );
    assert!(
        !receiver
            .current_status
            .invalid_value
            .load(Ordering::Acquire)
    );
}

#[test]
fn unarmed_pcm_invalidates_batch_without_publishing_first_audio() {
    let (mut receiver, mut producer) = prepare_receiver();
    assert_eq!(producer.author(&[0.5]).unwrap(), 1);
    receiver.execute_processing(&mut [0.0; 16]);
    assert!(
        receiver
            .current_status
            .invalid_value
            .load(Ordering::Acquire)
    );
    assert_eq!(
        receiver
            .current_status
            .first_sequence
            .load(Ordering::Acquire),
        0
    );
}
