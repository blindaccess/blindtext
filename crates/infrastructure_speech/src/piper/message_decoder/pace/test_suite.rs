use super::{CostPiper, DanielaDuration, Duration, ErrorRatePiper, NonZeroUsize, PacePiper};
use super::{RatePiper, SegmentPiper, WindowsPiper};

const MARGIN: usize = 13;
const CEILING: usize = 128;
/// Silent frames of a usual phrase, which are not played.
const SILENT: u32 = 4;
/// The most samples that Rubber Band keeps inside at 22,050 Hz.
const HELD: u64 = 1_200;

fn pace(cost: Duration, percentage: u8) -> PacePiper {
    let duration = DanielaDuration::new_item(percentage).unwrap();
    let ceiling = NonZeroUsize::new(CEILING).unwrap();
    PacePiper::new_item(22_050, duration, ceiling, CostPiper::new_item(cost, 1))
}

// Rubber Band only works above and below the usual speed.
fn held(percentage: u8) -> Duration {
    if percentage == 100 {
        return Duration::ZERO;
    }
    Duration::from_nanos(HELD * 1_000_000_000 / 22_050)
}

fn phrase(pace: PacePiper, frames: usize) -> RatePiper {
    RatePiper::new_item(pace, frames, MARGIN, Duration::ZERO)
}

fn range_segment(startup_state: usize, pictures: usize) -> SegmentPiper {
    SegmentPiper {
        startup_state,
        pictures: NonZeroUsize::new(pictures).unwrap(),
    }
}

// Plays a phrase on a device and returns the wait for the voice and the silence inside it.
fn play(micros: u64, percentage: u8, frames: usize) -> (Duration, Duration) {
    let (cost, held) = (Duration::from_micros(micros), held(percentage));
    let mut rate = phrase(pace(cost, percentage).with_held(held), frames);
    let playback = rate.pace.playback;
    let (mut clock, mut wait, mut silence) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
    let mut audio_end = Duration::ZERO;
    while let Some(segment) = rate.following() {
        let inference = cost * u32::try_from(rate.width(segment)).unwrap();
        clock += inference;
        let mut heard = u32::try_from(segment.pictures.get()).unwrap();
        if segment.startup_state == 0 {
            heard = heard.saturating_sub(SILENT);
            (wait, audio_end) = (clock, clock);
        }
        silence += clock.saturating_sub(audio_end);
        audio_end = audio_end.max(clock) + playback * heard;
        if segment.startup_state == 0 {
            audio_end = clock + audio_end.saturating_sub(clock + held);
        }
        if rate.is_last(segment) {
            audio_end += held;
        }
        rate.confirm(segment, inference, audio_end.saturating_sub(clock))
            .unwrap();
    }
    (wait, silence)
}

// The fast and the slow devices speak without gaps, at the usual speed and at the fastest ones.
#[test]
fn a_phrase_never_runs_out_of_audio() {
    for frames in [6, 36, 60, 120, 400] {
        for (micros, percentage) in [(300, 100), (1000, 100), (3000, 100), (5000, 100)] {
            assert_eq!(play(micros, percentage, frames).1, Duration::ZERO);
        }
        for (micros, percentage) in [(300, 57), (3000, 62), (3000, 57), (3000, 150)] {
            assert_eq!(play(micros, percentage, frames).1, Duration::ZERO);
        }
    }
}

// The voice waits for a short window, and a short word takes a single one.
#[test]
fn the_voice_starts_soon() {
    assert!(play(3000, 100, 400).0 <= Duration::from_millis(90));
    assert!(play(1000, 100, 400).0 <= Duration::from_millis(30));
    let word = phrase(pace(Duration::from_millis(3), 100), 29);
    assert_eq!(word.following(), Some(range_segment(0, 29)));
}

#[test]
fn a_single_slow_window_does_not_change_the_next_phrase() {
    let usual = pace(Duration::from_millis(3), 100);
    let first = phrase(usual, 400).following().unwrap();
    let mut rate = phrase(usual, 400);
    let slow = Duration::from_secs(1);
    rate.confirm(first, slow, Duration::ZERO).unwrap();
    assert_eq!(phrase(rate.pace(), 400).following(), Some(first));
    let second = rate.following().unwrap();
    rate.confirm(second, slow, Duration::ZERO).unwrap();
    assert_eq!(
        phrase(rate.pace(), 400).following().unwrap().pictures.get(),
        CEILING
    );
}

// Audio that is still playing leaves time for a larger and cheaper segment.
#[test]
fn a_phrase_that_follows_another_one_is_in_no_hurry() {
    let usual = pace(Duration::from_millis(3), 100);
    let rate = RatePiper::new_item(usual, 400, MARGIN, Duration::from_secs(2));
    assert_eq!(rate.following(), Some(range_segment(0, CEILING)));
}

#[test]
fn the_last_segment_takes_the_room_of_its_margin() {
    let slow = pace(Duration::from_millis(12), 100);
    assert_eq!(phrase(slow, 141).following(), Some(range_segment(0, 141)));
    assert_eq!(
        phrase(slow, 142).following(),
        Some(range_segment(0, CEILING))
    );
    assert_eq!(phrase(slow, 0).following(), None);
}

#[test]
fn a_failed_segment_is_repeated_and_only_the_proposal_is_confirmed() {
    let mut rate = phrase(pace(Duration::from_millis(3), 100), 400);
    let proposal = rate.following().unwrap();
    assert_eq!(rate.following(), Some(proposal));
    let another = range_segment(0, proposal.pictures.get() + 1);
    let confirm = |rate: &mut RatePiper, segment| {
        rate.confirm(segment, Duration::from_millis(3), Duration::ZERO)
    };
    assert_eq!(
        confirm(&mut rate, another),
        Err(ErrorRatePiper::SegmentNoPending)
    );
    assert_eq!(confirm(&mut rate, proposal), Ok(()));
    assert_eq!(
        confirm(&mut rate, proposal),
        Err(ErrorRatePiper::SegmentNoPending)
    );
}

#[test]
fn extreme_times_do_not_overflow() {
    for cost in [Duration::ZERO, Duration::MAX] {
        for pending in [Duration::ZERO, Duration::MAX] {
            let mut rate = RatePiper::new_item(pace(cost, 100), 400, MARGIN, pending);
            let segment = rate.following().unwrap();
            assert!(segment.pictures.get() <= CEILING);
            rate.confirm(segment, cost, pending).unwrap();
        }
    }
}

#[test]
fn fixed_windows_replace_the_adaptive_sizes() {
    let windows = WindowsPiper::new_item(32, 64, 16).unwrap();
    let mut rate = phrase(pace(Duration::ZERO, 100), 90).with_windows(Some(windows));
    for (start, pictures) in [(0, 16), (16, 32), (48, 42)] {
        let segment = rate.following().unwrap();
        assert_eq!(segment, range_segment(start, pictures));
        assert_eq!(rate.is_last(segment), start == 48);
        rate.confirm(segment, Duration::from_millis(9), Duration::ZERO)
            .unwrap();
    }
    assert_eq!(rate.following(), None);
}
