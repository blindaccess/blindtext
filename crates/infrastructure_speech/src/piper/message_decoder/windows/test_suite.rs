use super::{ErrorRatePiper, SegmentPiper, WindowsPiper};

// Follow a whole phrase and collect the start and the length of each segment.
fn segments(windows: WindowsPiper, total: usize) -> Vec<(usize, usize)> {
    let mut start = 0;
    std::iter::from_fn(|| {
        let SegmentPiper {
            startup_state,
            pictures,
        } = windows.segment(start, total)?;
        start += pictures.get();
        Some((startup_state, pictures.get()))
    })
    .collect()
}

#[test]
fn each_window_is_full_and_the_last_one_reaches_the_end() {
    let windows = WindowsPiper::new_item(32, 64, 16).unwrap();
    assert_eq!(segments(windows, 0), []);
    assert_eq!(segments(windows, 31), [(0, 31)]);
    assert_eq!(segments(windows, 32), [(0, 32)]);
    assert_eq!(segments(windows, 33), [(0, 16), (16, 17)]);
    assert_eq!(segments(windows, 64), [(0, 16), (16, 48)]);
    assert_eq!(segments(windows, 65), [(0, 16), (16, 32), (48, 17)]);
    assert_eq!(
        segments(windows, 97),
        [(0, 16), (16, 32), (48, 32), (80, 17)]
    );
}

#[test]
fn no_segment_needs_more_frames_than_its_window() {
    let windows = WindowsPiper::new_item(24, 40, 16).unwrap();
    for total in 1..200 {
        let mut covered = 0;
        for (start, length) in segments(windows, total) {
            assert_eq!(start, covered);
            covered += length;
            let context = (covered + 16).min(total) - start.saturating_sub(16);
            assert!(context <= if start == 0 { 24 } else { 40 });
        }
        assert_eq!(covered, total);
    }
}

#[test]
fn rejects_windows_without_room_for_a_segment() {
    for (first, following) in [(16, 64), (65, 64), (17, 32)] {
        assert_eq!(
            WindowsPiper::new_item(first, following, 16),
            Err(ErrorRatePiper::LimitsInvalid)
        );
    }
    assert!(WindowsPiper::new_item(17, 33, 16).is_ok());
}

// A width whose area cannot be counted is refused before any session is used.
#[test]
fn a_window_too_wide_to_count_is_refused() {
    assert!(WindowsPiper::new_item(32, 1 << 58, 13).is_err());
    assert!(WindowsPiper::new_item(32, super::WIDEST, 13).is_ok());
    assert!(WindowsPiper::new_item(32, super::WIDEST + 1, 13).is_err());
}
