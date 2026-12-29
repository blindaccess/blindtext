//! Tests of the synthesis output with initial-silence trimming: what reaches the ring.

#![allow(clippy::unwrap_used)]

use std::time::Duration;

use concurrency::{Consumer, Reading, create_ring};

use super::*;
use crate::espeak::{ModeSynthesis, Shared};

const TIMEOUT: Duration = Duration::from_secs(1);

fn order(shared_value: &Shared, id: u64) -> OrderText {
    OrderText::new(
        id,
        "a",
        shared_value.epoch.current_item(),
        ModeSynthesis::TextContent,
    )
    .unwrap()
}

/// All PCM published so far, in order, and whether the end of the order has already arrived.
fn clear_out(pcm: &mut Consumer<MessageText>) -> (Vec<f32>, bool) {
    let mut samples = Vec::new();
    let mut end_point = false;
    while let Reading::Element(correspondence) = pcm.receive() {
        match correspondence {
            MessageText::Pcm(block_segment) => {
                samples.extend_from_slice(&block_segment.samples[..block_segment.sequence_length]);
            }
            MessageText::End(..) => end_point = true,
        }
    }
    (samples, end_point)
}

fn scale_up(integer: i16) -> f32 {
    f32::from(integer) / 32768.0
}

#[test]
fn all_silent_chunk_is_skipped_and_split_silence_is_carried_forward() {
    let shared_value = Shared::capacity_limited(8).unwrap();
    let order = order(&shared_value, 1);
    let (mut transmit_message, mut receive) = create_ring(8).unwrap();
    let mut output_result =
        OutputSynthesis::new(&order, &mut transmit_message, &shared_value, TIMEOUT, None)
            .with_trim(TrimSilenceInitial::on());
    assert!(output_result.receive(&[0; SIZE_BLOCK * 2]));
    assert!(output_result.receive(&[0; 10]));
    assert_eq!(clear_out(&mut receive), (Vec::new(), false));
    assert!(output_result.receive(&[0, 0, 100, 0, -3]));
    output_result.finalize();
    let (samples, end_point) = clear_out(&mut receive);
    assert!(end_point);
    assert_eq!(samples, [100, 0, -3].map(scale_up));
}

#[test]
fn without_trim_publishes_initial_silence_whole() {
    let shared_value = Shared::capacity_limited(8).unwrap();
    let order = order(&shared_value, 1);
    let (mut transmit_message, mut receive) = create_ring(8).unwrap();
    let mut output_result =
        OutputSynthesis::new(&order, &mut transmit_message, &shared_value, TIMEOUT, None)
            .with_trim(TrimSilenceInitial::inactive());
    assert!(output_result.receive(&[0, 0, 100]));
    output_result.finalize();
    let (samples, _) = clear_out(&mut receive);
    assert_eq!(samples, [0, 0, 100].map(scale_up));
}

#[test]
fn each_new_command_trims_its_own_initial_silence() {
    let shared_value = Shared::capacity_limited(8).unwrap();
    let (mut transmit_message, mut receive) = create_ring(8).unwrap();
    for id in 1..=2 {
        let order = order(&shared_value, id);
        let mut output_result =
            OutputSynthesis::new(&order, &mut transmit_message, &shared_value, TIMEOUT, None)
                .with_trim(TrimSilenceInitial::on());
        assert!(output_result.receive(&[0, 0, 0, 7, 0, 0]));
        output_result.finalize();
        let (samples, end_point) = clear_out(&mut receive);
        assert!(end_point);
        assert_eq!(samples, [7, 0, 0].map(scale_up));
    }
}

#[test]
fn trims_final_silence_to_pause_threshold() {
    let shared_value = Shared::capacity_limited(8).unwrap();
    let order = order(&shared_value, 1);
    let (mut transmit_message, mut receive) = create_ring(8).unwrap();
    let mut output_result =
        OutputSynthesis::new(&order, &mut transmit_message, &shared_value, TIMEOUT, None)
            .with_trim_final(TrimSilenceFinal::trimming(2));
    assert!(output_result.receive(&[5, 0, 0, 0, 0, 0]));
    output_result.finalize();
    let (samples, end_point) = clear_out(&mut receive);
    assert!(end_point);
    assert_eq!(samples, [5, 0, 0].map(scale_up));
}

#[test]
fn internal_pause_is_preserved_whole() {
    let shared_value = Shared::capacity_limited(8).unwrap();
    let order = order(&shared_value, 1);
    let (mut transmit_message, mut receive) = create_ring(8).unwrap();
    let mut output_result =
        OutputSynthesis::new(&order, &mut transmit_message, &shared_value, TIMEOUT, None)
            .with_trim_final(TrimSilenceFinal::trimming(1));
    assert!(output_result.receive(&[5, 0, 0, 0, 0]));
    assert!(output_result.receive(&[0, 6, 0]));
    output_result.finalize();
    let (samples, end_point) = clear_out(&mut receive);
    assert!(end_point);
    // The five zeros of the pause between words come out whole; of the final zero, one is kept
    assert_eq!(samples, [5, 0, 0, 0, 0, 0, 6, 0].map(scale_up));
}

#[test]
fn retained_zeros_do_not_publish_extra_blocks() {
    let shared_value = Shared::capacity_limited(8).unwrap();
    let order = order(&shared_value, 1);
    let (mut transmit_message, mut receive) = create_ring(8).unwrap();
    let mut output_result =
        OutputSynthesis::new(&order, &mut transmit_message, &shared_value, TIMEOUT, None)
            .with_trim_final(TrimSilenceFinal::trimming(3));
    assert!(output_result.receive(&[9; SIZE_BLOCK]));
    assert!(output_result.receive(&[0; SIZE_BLOCK]));
    output_result.finalize();
    let (samples, end_point) = clear_out(&mut receive);
    assert!(end_point);
    assert_eq!(samples.len(), SIZE_BLOCK + 3);
    assert_eq!(&samples[..SIZE_BLOCK], &[scale_up(9); SIZE_BLOCK][..]);
    assert_eq!(&samples[SIZE_BLOCK..], &[0.0_f32; 3][..]);
}

#[test]
fn cutoff_command_does_not_publish_queued_audio() {
    let shared_value = Shared::capacity_limited(8).unwrap();
    let (mut transmit_message, mut receive) = create_ring(8).unwrap();
    let first_entry = order(&shared_value, 1);
    {
        let mut output_result = OutputSynthesis::new(
            &first_entry,
            &mut transmit_message,
            &shared_value,
            TIMEOUT,
            None,
        )
        .with_trim_final(TrimSilenceFinal::trimming(30));
        assert!(output_result.receive(&[5, 0, 0, 0]));
        // The cut abandons the output without finishing: the held tail is silence and is not
        // published
    }
    let second_entry = order(&shared_value, 2);
    let mut output_result = OutputSynthesis::new(
        &second_entry,
        &mut transmit_message,
        &shared_value,
        TIMEOUT,
        None,
    )
    .with_trim_final(TrimSilenceFinal::trimming(30));
    assert!(output_result.receive(&[7]));
    output_result.finalize();
    let (samples, end_point) = clear_out(&mut receive);
    assert!(end_point);
    // The first order did not manage to publish anything; the second leaves its signal and its
    // minimum pause
    let mut expected_items = [7].map(scale_up).to_vec();
    expected_items.extend([0.0_f32; 30]);
    assert_eq!(samples, expected_items);
}

// The cut comes when the samples are already in the block, before the end of the phrase.
#[test]
fn a_cut_before_the_end_leaves_what_was_held() {
    let shared_value = Shared::capacity_limited(8).unwrap();
    let (mut transmit_message, mut receive) = create_ring(8).unwrap();
    for (samples, is_cut) in [([5, 6], true), ([7, 8], false)] {
        let order = order(&shared_value, 1);
        let mut output_result =
            OutputSynthesis::new(&order, &mut transmit_message, &shared_value, TIMEOUT, None);
        assert!(output_result.receive(&samples));
        if is_cut {
            shared_value.epoch.move_ahead().unwrap();
        }
        assert_eq!(output_result.finalize(), !is_cut);
        let heard = if is_cut {
            Vec::new()
        } else {
            samples.map(scale_up).to_vec()
        };
        assert_eq!(clear_out(&mut receive), (heard, !is_cut));
    }
}

#[test]
fn empty_synthesis_publishes_neither_audio_nor_pause() {
    let shared_value = Shared::capacity_limited(8).unwrap();
    let order = order(&shared_value, 1);
    let (mut transmit_message, mut receive) = create_ring(8).unwrap();
    let output_result =
        OutputSynthesis::new(&order, &mut transmit_message, &shared_value, TIMEOUT, None)
            .with_trim(TrimSilenceInitial::on())
            .with_trim_final(TrimSilenceFinal::trimming(30));
    output_result.finalize();
    let (samples, end_point) = clear_out(&mut receive);
    assert!(end_point);
    assert_eq!(samples, Vec::<f32>::new());
}

#[test]
fn without_final_trim_entire_queue_is_published() {
    let shared_value = Shared::capacity_limited(8).unwrap();
    let order = order(&shared_value, 1);
    let (mut transmit_message, mut receive) = create_ring(8).unwrap();
    let mut output_result =
        OutputSynthesis::new(&order, &mut transmit_message, &shared_value, TIMEOUT, None)
            .with_trim_final(TrimSilenceFinal::inactive());
    assert!(output_result.receive(&[5, 0, 0, 0]));
    output_result.finalize();
    let (samples, end_point) = clear_out(&mut receive);
    assert!(end_point);
    assert_eq!(samples, [5, 0, 0, 0].map(scale_up));
}

#[test]
fn both_trims_coexist_in_same_order() {
    let shared_value = Shared::capacity_limited(8).unwrap();
    let order = order(&shared_value, 1);
    let (mut transmit_message, mut receive) = create_ring(8).unwrap();
    let mut output_result =
        OutputSynthesis::new(&order, &mut transmit_message, &shared_value, TIMEOUT, None)
            .with_trim(TrimSilenceInitial::on())
            .with_trim_final(TrimSilenceFinal::trimming(1));
    assert!(output_result.receive(&[0, 0, 5, 0, 0, 0, 0]));
    output_result.finalize();
    let (samples, end_point) = clear_out(&mut receive);
    assert!(end_point);
    assert_eq!(samples, [5, 0].map(scale_up));
}

#[test]
fn trailing_zeros_are_trimmed_across_chunks() {
    let shared_value = Shared::capacity_limited(8).unwrap();
    let order = order(&shared_value, 1);
    let (mut transmit_message, mut receive) = create_ring(8).unwrap();
    let mut output_result =
        OutputSynthesis::new(&order, &mut transmit_message, &shared_value, TIMEOUT, None)
            .with_trim_final(TrimSilenceFinal::trimming(2));
    assert!(output_result.receive(&[5, 0, 0]));
    assert!(output_result.receive(&[0, 0]));
    assert!(output_result.receive(&[]));
    output_result.finalize();
    let (samples, end_point) = clear_out(&mut receive);
    assert!(end_point);
    assert_eq!(samples, [5, 0, 0].map(scale_up));
}

#[test]
fn maximum_pause_caps_internal_pause_before_ring_submission() {
    let shared_value = Shared::capacity_limited(8).unwrap();
    let order = order(&shared_value, 1);
    let (mut transmit_message, mut receive) = create_ring(8).unwrap();
    let mut output_result =
        OutputSynthesis::new(&order, &mut transmit_message, &shared_value, TIMEOUT, None)
            .with_trim_final(TrimSilenceFinal::trimming(0).with_maximum_interior(Some(4)));
    // The 9-zero pause arrives split into two chunks
    assert!(output_result.receive(&[5, 0, 0, 6, 0, 0, 0, 0]));
    assert!(output_result.receive(&[0, 0, 0, 0, 0, 7, 0, 0]));
    output_result.finalize();
    let (samples, end_point) = clear_out(&mut receive);
    assert!(end_point);
    assert_eq!(samples, [5, 0, 0, 6, 0, 0, 0, 0, 7].map(scale_up));
}

#[test]
fn without_maximum_pause_internal_pause_is_preserved() {
    let shared_value = Shared::capacity_limited(8).unwrap();
    let order = order(&shared_value, 1);
    let (mut transmit_message, mut receive) = create_ring(8).unwrap();
    let mut output_result =
        OutputSynthesis::new(&order, &mut transmit_message, &shared_value, TIMEOUT, None)
            .with_trim_final(TrimSilenceFinal::trimming(0));
    assert!(output_result.receive(&[6, 0, 0, 0, 0, 0, 0, 7]));
    output_result.finalize();
    let (samples, _) = clear_out(&mut receive);
    assert_eq!(samples, [6, 0, 0, 0, 0, 0, 0, 7].map(scale_up));
}
