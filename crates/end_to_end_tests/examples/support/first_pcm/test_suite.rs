#![cfg(test)]
#![allow(clippy::unwrap_used)]

use super::*;

fn prepare_receiver() -> (Recipient, ProducerAudio<64>) {
    let (control, mut producer, processor) = create_stream_audio::<64>(128).unwrap();
    producer
        .prepare_generation(&control.current().unwrap())
        .unwrap();
    let receiver = Recipient {
        processor,
        current_status: Arc::new(State::new()),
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

// Twenty seconds of voice that goes on sounding are not a delay, and the silence after them is.
#[test]
fn only_a_voice_that_stops_runs_out_of_time() {
    let start = Instant::now();
    let after = |seconds| start + Duration::from_secs(seconds);
    let mut patience = Patience::new(7, start);
    let first = Some(after(1));
    for second in 1..=20 {
        assert!(
            !patience.is_over(7 + second, first, after(second)),
            "{second}"
        );
    }
    assert!(!patience.is_over(27, first, after(34)));
    assert!(patience.is_over(27, first, after(35)));
    // without a first sound the time is the one since the order, also if silence is taken
    for silence in [0, 1] {
        let mut patience = Patience::new(7, start);
        for second in 1..15 {
            let taken = 7 + second * silence;
            assert!(!patience.is_over(taken, None, after(second)), "{second}");
        }
        assert!(patience.is_over(7 + 15 * silence, None, after(15)));
    }
    // what counts is when it sounded, and not when somebody looked
    for (sounded, is_late) in [(14, false), (15, true)] {
        let mut patience = Patience::new(7, start);
        let first = Some(after(sounded));
        assert_eq!(patience.is_over(8, first, after(16)), is_late);
    }
}
