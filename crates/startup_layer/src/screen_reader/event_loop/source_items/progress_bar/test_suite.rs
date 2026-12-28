use super::super::super::test_events::{declare_old, mirror_with};
use super::*;

const START: Duration = Duration::from_secs(100);

// Replay updates of (seconds, bar, percent) and keep the ones that are said.
fn said(updates: &[(u64, u32, f64)]) -> Vec<(u64, u32, u8)> {
    let base = Instant::now();
    let mut bars = SpokenBars::new_item();
    let mut phrases = Vec::new();
    for &(seconds, bar, percent) in updates {
        let update = ProgressAnnouncement {
            object: ObjectId::new_item(bar).unwrap(),
            percent: ProgressPercent::from_range(percent, 0.0, 100.0).unwrap(),
            time: base + START + Duration::from_secs(seconds),
        };
        if bars.record(update) {
            phrases.push((seconds, bar, update.percent.value()));
        }
    }
    phrases
}

#[test]
fn one_bar_speaks_every_ten_seconds_and_at_its_end() {
    let updates: Vec<_> = (0..=25)
        .map(|second| {
            let percent = u32::try_from(second).unwrap() * 4;
            (second, 1, f64::from(percent))
        })
        .collect();
    assert_eq!(
        said(&updates),
        [(0, 1, 0), (10, 1, 40), (20, 1, 80), (25, 1, 100)]
    );
}

#[test]
fn a_bar_that_restarts_for_each_file_does_not_speak_without_end() {
    let updates: Vec<_> = (0..40)
        .map(|second| (second, 1, if second % 2 == 0 { 0.0 } else { 100.0 }))
        .collect();
    let phrases = said(&updates);
    assert_eq!(phrases.first(), Some(&(0, 1, 0)));
    assert!(phrases.len() <= 8);
}

#[test]
fn many_bars_together_leave_two_seconds_between_phrases() {
    let updates: Vec<_> = (0..60)
        .flat_map(|second| (1..=20).map(move |bar| (second, bar, f64::from(bar) + 1.0)))
        .collect();
    let phrases = said(&updates);
    assert!(phrases.len() >= 2);
    assert!(phrases.windows(2).all(|pair| pair[1].0 - pair[0].0 >= 2));
}

#[test]
fn an_end_close_to_another_phrase_is_asked_again() {
    let base = Instant::now();
    let object = |id| ObjectId::new_item(id).unwrap();
    let update = |id, percent, seconds| ProgressAnnouncement {
        object: object(id),
        percent: ProgressPercent::from_range(percent, 0.0, 100.0).unwrap(),
        time: base + Duration::from_secs(seconds),
    };
    let mut bars = SpokenBars::new_item();
    assert!(bars.record(update(1, 30.0, 10)));
    // two of them end together, and the first one tells it twice
    assert!(!bars.record(update(2, 100.0, 11)));
    assert!(!bars.record(update(3, 100.0, 11)));
    assert!(!bars.record(update(2, 100.0, 11)));
    assert_eq!(bars.ended_bar(base + Duration::from_secs(11)), None);
    assert_eq!(
        bars.ended_bar(base + Duration::from_secs(12)),
        Some(object(2))
    );
    assert!(bars.record(update(2, 100.0, 12)));
    assert_eq!(bars.ended_bar(base + Duration::from_secs(13)), None);
    assert_eq!(
        bars.ended_bar(base + Duration::from_secs(14)),
        Some(object(3))
    );
    assert!(bars.record(update(3, 100.0, 14)));
    assert_eq!(bars.ended_bar(base + Duration::from_secs(20)), None);
}

// A bar that may be something else by now is asked what it is before its value is said.
#[test]
fn a_bar_with_another_role_is_in_doubt() {
    let mut mirror = mirror_with(":1.7", "/bar", "Copy", Role::BarOfProgress);
    let bar = mirror.id_de(":1.7", "/bar").unwrap();
    assert!(!role_in_doubt(&mirror, bar));
    declare_old(&mut mirror, ":1.7", "/bar", "accessible-role");
    assert!(role_in_doubt(&mirror, bar));
}
