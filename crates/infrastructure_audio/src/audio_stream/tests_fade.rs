//! integration tests of the stream with the mono fade. include as a child module of `audio_stream.rs`.
#![allow(clippy::unwrap_used)]

use super::*;

#[test]
fn discards_partial_and_old_queue_and_counts_only_new_input() {
    let (control, mut producer, processor) = create_stream_audio::<2>(3).unwrap();
    let mut processor = processor.with_fade_cutoff(3).unwrap();
    let old_item = control.current_item().unwrap();
    producer.prepare_generation(&old_item).unwrap();
    assert_eq!(
        producer.author(&[0.125, 0.25, 0.5, 0.75, 0.0625, 0.125]),
        Ok(6)
    );

    let mut output_samples = [0.0; 3];
    let summary = processor.execute_processing(&mut output_samples);
    assert_eq!(output_samples, [0.125, 0.25, 0.5]);
    assert_eq!(summary.copied_items, 3);

    let new_instance = control.cut_off().unwrap();
    producer.prepare_generation(&new_instance).unwrap();
    assert_eq!(producer.author(&[0.125, 0.25, 0.5]), Ok(3));

    let mut output_result = [9.0; 8];
    let summary = processor.execute_processing(&mut output_result);
    assert_eq!(output_result, [0.5, 0.25, 0.0, 0.0, 0.125, 0.5, 0.0, 0.0]);
    assert_eq!(summary.copied_items, 3);
    assert_eq!(summary.dropped_items, 3);
}

#[test]
fn fade_persists_across_buffers_without_empty_destination_advance() {
    let (control, mut producer, processor) = create_stream_audio::<2>(2).unwrap();
    let mut processor = processor.with_fade_cutoff(4).unwrap();
    producer
        .prepare_generation(&control.current_item().unwrap())
        .unwrap();
    producer.author(&[0.5]).unwrap();
    let mut starting = [0.0; 1];
    processor.execute_processing(&mut starting);
    assert_eq!(starting, [0.5]);

    control.cut_off().unwrap();
    assert_eq!(
        processor.execute_processing(&mut []),
        SummaryAudio::default()
    );
    let mut first_entry = [0.0; 1];
    let mut second_entry = [0.0; 2];
    assert_eq!(
        processor.execute_processing(&mut first_entry).copied_items,
        0
    );
    assert_eq!(
        processor.execute_processing(&mut second_entry).copied_items,
        0
    );
    assert_eq!(first_entry, [0.5]);
    assert_eq!(second_entry, [1.0 / 3.0, 1.0 / 6.0]);

    let mut last_item = [7.0; 1];
    processor.execute_processing(&mut last_item);
    assert_eq!(last_item, [0.0]);
}

#[test]
fn repeated_cutoffs_do_not_extend_synthetic_queue() {
    let (control, mut producer, processor) = create_stream_audio::<2>(2).unwrap();
    let mut processor = processor.with_fade_cutoff(2).unwrap();
    producer
        .prepare_generation(&control.current_item().unwrap())
        .unwrap();
    producer.author(&[0.5]).unwrap();
    let mut starting = [0.0; 1];
    processor.execute_processing(&mut starting);

    control.cut_off().unwrap();
    let mut first_frame = [0.0; 1];
    processor.execute_processing(&mut first_frame);
    assert_eq!(first_frame, [0.5]);
    control.cut_off().unwrap();

    let mut remainder = [9.0; 2];
    processor.execute_processing(&mut remainder);
    assert_eq!(remainder, [0.0, 0.0]);
}

#[test]
fn underflow_uses_last_real_zero_and_rearms_input() {
    let (control, mut producer, processor) = create_stream_audio::<2>(2).unwrap();
    let mut processor = processor.with_fade_cutoff(3).unwrap();
    producer
        .prepare_generation(&control.current_item().unwrap())
        .unwrap();
    producer.author(&[0.5]).unwrap();
    let mut starting = [0.0; 1];
    processor.execute_processing(&mut starting);
    let mut quiet = [9.0; 2];
    processor.execute_processing(&mut quiet);
    assert_eq!(quiet, [0.0, 0.0]);

    let new_instance = control.cut_off().unwrap();
    producer.prepare_generation(&new_instance).unwrap();
    producer.author(&[0.5, 0.5, 0.5]).unwrap();
    let mut input_entry = [0.0; 3];
    let summary = processor.execute_processing(&mut input_entry);
    assert_eq!(input_entry, [0.0, 0.25, 0.5]);
    assert_eq!(summary.copied_items, 3);
}

#[test]
fn exhaustion_during_synthetic_queue_mutes_and_discards_pending() {
    let (control, mut producer, processor) = create_stream_audio::<2>(2).unwrap();
    let mut processor = processor.with_fade_cutoff(3).unwrap();
    producer
        .prepare_generation(&control.current_item().unwrap())
        .unwrap();
    producer.author(&[0.5, 0.25, 0.125, 0.0625]).unwrap();
    let mut starting = [0.0; 1];
    processor.execute_processing(&mut starting);
    control.cut_off().unwrap();

    let mut start_queue = [0.0; 1];
    processor.execute_processing(&mut start_queue);
    assert_eq!(start_queue, [0.5]);
    control.0.exhausted.store(true, Ordering::Release);

    let mut output_final = [9.0; 4];
    let summary = processor.execute_processing(&mut output_final);
    assert_eq!(output_final, [0.0; 4]);
    assert_eq!(summary.copied_items, 0);
    assert_eq!(summary.dropped_items, 3);
}

#[test]
fn invalid_duration_fails_while_zero_keeps_direct_cutoff() {
    for invalidates in [1, 4097] {
        let (_, _, processor) = create_stream_audio::<2>(1).unwrap();
        assert!(matches!(
            processor.with_fade_cutoff(invalidates),
            Err(ErrorStreamAudio::DurationFadeInvalidates)
        ));
    }

    let (control, mut producer, processor) = create_stream_audio::<2>(2).unwrap();
    let mut processor = processor.with_fade_cutoff(0).unwrap();
    producer
        .prepare_generation(&control.current_item().unwrap())
        .unwrap();
    producer.author(&[0.5]).unwrap();
    let mut starting = [0.0; 1];
    processor.execute_processing(&mut starting);
    let new_instance = control.cut_off().unwrap();
    producer.prepare_generation(&new_instance).unwrap();
    producer.author(&[0.25, 0.5]).unwrap();
    let mut output_result = [0.0; 2];
    let summary = processor.execute_processing(&mut output_result);
    assert_eq!(output_result, [0.25, 0.5]);
    assert_eq!(summary.copied_items, 2);
}

#[test]
fn finite_negative_limit_does_not_overflow_and_other_session_starts_directly() {
    let (control, mut producer, processor) = create_stream_audio::<1>(3).unwrap();
    let mut processor = processor.with_fade_cutoff(3).unwrap();
    producer
        .prepare_generation(&control.current_item().unwrap())
        .unwrap();
    producer.author(&[-f32::MAX]).unwrap();
    let mut starting = [0.0; 1];
    processor.execute_processing(&mut starting);
    assert_eq!(starting, [-f32::MAX]);
    control.cut_off().unwrap();
    let mut pending_queue = [0.0; 3];
    processor.execute_processing(&mut pending_queue);
    assert_eq!(pending_queue, [-f32::MAX, -f32::MAX / 2.0, 0.0]);

    let (other_session, mut other_producer, mut other_processor) =
        create_stream_audio::<1>(1).unwrap();
    other_producer
        .prepare_generation(&other_session.current_item().unwrap())
        .unwrap();
    other_producer.author(&[-f32::MAX]).unwrap();
    let mut output_result = [0.0; 1];
    other_processor.execute_processing(&mut output_result);
    assert_eq!(output_result, [-f32::MAX]);
}

#[test]
fn reconnect_discards_partial_and_queue_then_resumes_without_old_voice() {
    let (control, mut producer, processor) = create_stream_audio::<2>(3).unwrap();
    let mut processor = processor.with_fade_cutoff(3).unwrap();
    let old_item = control.current_item().unwrap();
    producer.prepare_generation(&old_item).unwrap();
    assert_eq!(
        producer.author(&[0.5, 0.25, 0.125, 0.0625, 0.03125, 0.015_625]),
        Ok(6)
    );
    let mut emitted_event = [0.0; 1];
    processor.execute_processing(&mut emitted_event);
    assert_eq!(emitted_event, [0.5]);

    assert_eq!(processor.discard_for_reconnection(), Ok(5));
    assert_eq!(
        producer.prepare_generation(&old_item),
        Err(ErrorStreamAudio::GenerationObsolete)
    );
    let new_instance = control.current_item().unwrap();
    producer.prepare_generation(&new_instance).unwrap();
    assert_eq!(producer.author(&[0.75, 0.625]), Ok(2));
    let mut output_result = [0.0; 2];
    let summary = processor.execute_processing(&mut output_result);
    assert_eq!(output_result, [0.75, 0.625]);
    assert_eq!(summary.copied_items, 2);
    assert_eq!(summary.dropped_items, 0);
}

#[test]
fn reconnect_clears_stream_and_mutes_pending_fade() {
    let (control, mut producer, processor) = create_stream_audio::<2>(2).unwrap();
    let mut processor = processor.with_fade_cutoff(3).unwrap();
    let old_item = control.current_item().unwrap();
    producer.prepare_generation(&old_item).unwrap();
    producer.author(&[0.5, 0.25]).unwrap();
    let mut first_entry = [0.0; 1];
    processor.execute_processing(&mut first_entry);
    control.cut_off().unwrap();
    processor.execute_processing(&mut first_entry);
    assert_eq!(first_entry, [0.5]); // the fade out had begun before the server was lost.
    assert_eq!(processor.discard_for_reconnection(), Ok(1));
    let new_instance = control.current_item().unwrap();
    producer.prepare_generation(&new_instance).unwrap();
    producer.author(&[0.75]).unwrap();
    let mut output_result = [0.0; 1];
    processor.execute_processing(&mut output_result);
    assert_eq!(output_result, [0.75]);
}
