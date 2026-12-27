//! tests of the position of the first non-zero sample that the processor copies.

#![allow(clippy::unwrap_used)]

use super::*;

/// a stream of blocks of `N` samples with the initial generation prepared.
fn audio_stream<const N: usize>(
    blocks: usize,
) -> (ControlAudio, ProducerAudio<N>, ProcessorAudio<N>) {
    let (control, mut producer, processor) = create_stream_audio::<N>(blocks).unwrap();
    producer
        .prepare_generation(&control.current_item().unwrap())
        .unwrap();
    (control, producer, processor)
}

#[test]
fn no_copied_samples_means_no_first_nonzero_sample() {
    let (_control, _producer, mut processor) = audio_stream::<4>(4);
    assert_eq!(
        processor.execute_processing(&mut [0.0; 8]).first_no_null,
        None
    );
}

#[test]
fn copied_silence_is_not_counted_and_position_tracks_output() {
    let (_control, mut producer, mut processor) = audio_stream::<4>(4);
    assert_eq!(producer.author(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0]), Ok(7));
    let mut output_result = [9.0; 16];
    let summary = processor.execute_processing(&mut output_result);
    assert_eq!(summary.copied_items, 7);
    assert_eq!(summary.first_no_null, Some(5));
}

#[test]
fn silent_only_callback_does_not_mark_but_next_callback_does() {
    let (_control, mut producer, mut processor) = audio_stream::<4>(4);
    assert_eq!(producer.author(&[0.0; 4]), Ok(4));
    let first_element = processor.execute_processing(&mut [1.0; 8]);
    assert_eq!(
        (first_element.copied_items, first_element.first_no_null),
        (4, None)
    );
    assert_eq!(producer.author(&[0.0, 0.25]), Ok(2));
    let second_item = processor.execute_processing(&mut [1.0; 8]);
    assert_eq!(
        (second_item.copied_items, second_item.first_no_null),
        (2, Some(1))
    );
}

#[test]
fn cutoff_queue_is_not_counted_and_new_voice_is_selected_afterward() {
    let (control, mut producer, processor) = audio_stream::<2>(4);
    let mut processor = processor.with_fade_cutoff(3).unwrap();
    producer.author(&[0.5, 0.5]).unwrap();
    processor.execute_processing(&mut [0.0; 2]);
    let new_instance = control.cut_off().unwrap();
    producer.prepare_generation(&new_instance).unwrap();
    producer.author(&[0.0, 0.0, 0.5]).unwrap();
    let mut output_result = [9.0; 8];
    let summary = processor.execute_processing(&mut output_result);
    assert!(output_result[0] != 0.0, "la cola del corte sale primero");
    assert_eq!(summary.copied_items, 3);
    assert!(
        summary
            .first_no_null
            .is_some_and(|item_position| item_position >= 3),
        "la cola sintética no es la voz nueva: {summary:?}"
    );
}
