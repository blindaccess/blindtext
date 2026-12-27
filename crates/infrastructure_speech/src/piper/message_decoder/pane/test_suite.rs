use std::num::NonZeroUsize;

use super::{CHANNELS, ErrorDecoderPiper, FormLatentPiper, SegmentPiper, WindowPiper};

fn range_segment(startup_state: usize, pictures: usize) -> SegmentPiper {
    SegmentPiper {
        startup_state,
        pictures: NonZeroUsize::new(pictures).unwrap(),
    }
}

#[test]
fn trims_both_edges_and_emits_final_partial_block() {
    for (startup_state, context, pcm) in [
        (0, 0..7, 0..1024),
        (4, 1..11, 768..1792),
        (8, 5..11, 768..1536),
    ] {
        let pane = WindowPiper::calculate(range_segment(startup_state, 4), 11, 3).unwrap();
        assert_eq!(pane.context, context);
        assert_eq!(pane.center_pcm(), pcm);
        assert_eq!(pane.samples(), i64::try_from(pane.width() * 256).unwrap());
    }
}

#[test]
fn short_latent_period_is_covered_even_with_large_margin_and_request() {
    let pane = WindowPiper::calculate(range_segment(0, usize::MAX), 1, usize::MAX).unwrap();
    assert_eq!(pane.context, 0..1);
    assert_eq!(pane.center_pcm(), 0..256);
}

#[test]
fn rejects_exclusive_limit_and_unrepresentable_pcm_count() {
    assert!(matches!(
        WindowPiper::calculate(range_segment(3, 1), 3, 0),
        Err(ErrorDecoderPiper::StartOutsideOfLatent)
    ));
    assert!(matches!(
        WindowPiper::calculate(range_segment(0, 1), usize::MAX, usize::MAX),
        Err(ErrorDecoderPiper::DimensionOutsideOfRange)
    ));
}

#[test]
fn copies_each_channel_segment_and_preserves_area_tail() {
    let pane = WindowPiper::calculate(range_segment(2, 1), 5, 1).unwrap();
    let form = FormLatentPiper {
        channels: CHANNELS,
        pictures: 5,
    };
    let mut latent = [0.0; CHANNELS * 5];
    for (item_index, audio_channel) in latent.as_chunks_mut::<5>().0.iter_mut().enumerate() {
        let startup_state = f32::from(u16::try_from(item_index * 5).unwrap());
        audio_channel.copy_from_slice(&[
            startup_state,
            startup_state + 1.0,
            startup_state + 2.0,
            startup_state + 3.0,
            startup_state + 4.0,
        ]);
    }
    let mut area = [-1.0; CHANNELS * 3 + 1];
    let value_copy = pane.copy_latent(&latent, form, &mut area).unwrap();
    assert_eq!(&value_copy[..6], &[1.0, 2.0, 3.0, 6.0, 7.0, 8.0]);
    assert_eq!(
        &value_copy[CHANNELS * 3 - 3..],
        &latent[CHANNELS * 5 - 4..CHANNELS * 5 - 1]
    );
    assert_eq!(area[CHANNELS * 3], -1.0);
}

#[test]
fn rejects_short_area_without_writing_and_reports_size() {
    let pane = WindowPiper::calculate(range_segment(2, 1), 5, 1).unwrap();
    let form = FormLatentPiper {
        channels: CHANNELS,
        pictures: 5,
    };
    let latent = [0.0; CHANNELS * 5];
    let mut area = [-1.0; CHANNELS * 3 - 1];
    assert!(matches!(
        pane.copy_latent(&latent, form, &mut area),
        Err(ErrorDecoderPiper::AreaInsufficient { necessary_items }) if necessary_items == CHANNELS * 3
    ));
    assert!(
        area.iter()
            .all(|demonstration| demonstration.to_bits() == (-1.0_f32).to_bits())
    );
}

#[test]
fn calculates_maximum_area_and_rejects_overflow() {
    assert_eq!(
        WindowPiper::capacity_area(range_segment(0, 8).pictures, 16).unwrap(),
        40 * CHANNELS
    );
    assert!(matches!(
        WindowPiper::capacity_area(NonZeroUsize::MIN, usize::MAX),
        Err(ErrorDecoderPiper::DimensionOutsideOfRange)
    ));
}

#[test]
fn a_fixed_window_uses_earlier_frames_before_repeating_the_last_one() {
    let near_the_end = WindowPiper::calculate(range_segment(80, 20), 100, 16).unwrap();
    let pane = near_the_end.widen(64, 100).unwrap();
    assert_eq!((pane.context.clone(), pane.padding), (36..100, 0));
    assert_eq!(pane.center_pcm(), 44 * 256..64 * 256);
    assert_eq!((pane.width(), pane.samples()), (64, 64 * 256));

    let whole_phrase = WindowPiper::calculate(range_segment(16, 34), 50, 16).unwrap();
    let pane = whole_phrase.widen(64, 50).unwrap();
    assert_eq!((pane.context.clone(), pane.padding), (0..50, 14));
    assert_eq!(pane.center_pcm(), 16 * 256..50 * 256);
    assert_eq!((pane.width(), pane.samples()), (64, 64 * 256));

    let too_wide = WindowPiper::calculate(range_segment(16, 33), 100, 16).unwrap();
    assert!(matches!(
        too_wide.widen(64, 100),
        Err(ErrorDecoderPiper::DimensionOutsideOfRange)
    ));
}

#[test]
fn the_end_of_a_short_phrase_repeats_the_last_frame_of_each_channel() {
    let pane = WindowPiper::calculate(range_segment(0, 2), 2, 1).unwrap();
    let pane = pane.widen(4, 2).unwrap();
    let form = FormLatentPiper {
        channels: CHANNELS,
        pictures: 2,
    };
    let mut latent = [0.0; CHANNELS * 2];
    latent[..4].copy_from_slice(&[1.0, 2.0, 3.0, 4.0]);
    let mut area = [-1.0; CHANNELS * 4];
    let window = pane.copy_latent(&latent, form, &mut area).unwrap();
    assert_eq!(&window[..8], &[1.0, 2.0, 2.0, 2.0, 3.0, 4.0, 4.0, 4.0]);
}
