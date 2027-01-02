use super::*;

const START: Duration = Duration::from_secs(100);

fn object(id: u32) -> ObjectId {
    ObjectId::new(id).unwrap()
}

// A value of a bar some seconds after a moment.
fn value(base: Instant, (seconds, bar, percent): (u64, u32, f64)) -> ProgressValue {
    ProgressValue {
        object: object(bar),
        percent: ProgressPercent::from_range(percent, 0.0, 100.0).unwrap(),
        time: base + Duration::from_secs(seconds),
    }
}

// Replay values of (seconds, bar, percent) and keep the ones that are said.
fn said(values: &[(u64, u32, f64)]) -> Vec<(u64, u32, u8)> {
    let base = Instant::now() + START;
    let mut bars = ProgressWatch::default();
    let mut phrases = Vec::new();
    for &one in values {
        let update = value(base, one);
        if bars.admit(update) {
            phrases.push((one.0, one.1, update.percent.value()));
        }
    }
    phrases
}

#[test]
fn one_bar_speaks_every_ten_seconds_and_at_its_end() {
    let values: Vec<_> = (0..=25)
        .map(|second| {
            let percent = u32::try_from(second).unwrap() * 4;
            (second, 1, f64::from(percent))
        })
        .collect();
    assert_eq!(
        said(&values),
        [(0, 1, 0), (10, 1, 40), (20, 1, 80), (25, 1, 100)]
    );
}

#[test]
fn a_bar_that_restarts_for_each_file_does_not_speak_without_end() {
    let values: Vec<_> = (0..40)
        .map(|second| (second, 1, if second % 2 == 0 { 0.0 } else { 100.0 }))
        .collect();
    let phrases = said(&values);
    assert_eq!(phrases.first(), Some(&(0, 1, 0)));
    assert!(phrases.len() <= 8);
}

#[test]
fn many_bars_together_leave_two_seconds_between_phrases() {
    let values: Vec<_> = (0..60)
        .flat_map(|second| (1..=20).map(move |bar| (second, bar, f64::from(bar) + 1.0)))
        .collect();
    let phrases = said(&values);
    assert!(phrases.len() >= 2);
    assert!(phrases.windows(2).all(|pair| pair[1].0 - pair[0].0 >= 2));
}

#[test]
fn an_end_close_to_another_phrase_is_asked_again() {
    let base = Instant::now();
    let after = |seconds| base + Duration::from_secs(seconds);
    let mut bars = ProgressWatch::default();
    assert!(bars.admit(value(base, (10, 1, 30.0))));
    // two of them end together, and the first one tells it twice
    assert!(!bars.admit(value(base, (11, 2, 100.0))));
    assert!(!bars.admit(value(base, (11, 3, 100.0))));
    assert!(!bars.admit(value(base, (11, 2, 100.0))));
    assert_eq!(bars.next_bar(after(11)), None);
    assert_eq!(bars.next_bar(after(12)), Some(object(2)));
    assert!(bars.admit(value(base, (12, 2, 100.0))));
    assert_eq!(bars.next_bar(after(13)), None);
    assert_eq!(bars.next_bar(after(14)), Some(object(3)));
    assert!(bars.admit(value(base, (14, 3, 100.0))));
    assert_eq!(bars.next_bar(after(20)), None);
}

// Bars are asked in the order of their changes, each one once, and an end takes its turn among them.
#[test]
fn a_changed_bar_is_asked_once_and_takes_turns_with_an_end() {
    let base = Instant::now();
    let mut bars = ProgressWatch::default();
    bars.put_off(object(9), value(base, (0, 9, 100.0)).percent);
    for id in [2, 1, 2] {
        bars.enqueue(object(id));
    }
    let asked: Vec<_> = std::iter::from_fn(|| bars.next_bar(base)).collect();
    assert_eq!(asked, [2, 9, 1].map(object));
}

// Another bar changes before each question, and the one that ended is asked all the same.
#[test]
fn a_bar_that_never_stops_does_not_hold_an_end() {
    let base = Instant::now();
    let mut bars = ProgressWatch::default();
    assert!(bars.admit(value(base, (0, 1, 30.0))));
    assert!(!bars.admit(value(base, (1, 2, 100.0))));
    let asked: Vec<_> = (1..5)
        .filter_map(|second| {
            bars.enqueue(object(1));
            bars.next_bar(base + Duration::from_secs(second))
        })
        .collect();
    assert_eq!(asked, [1, 2, 1, 1].map(object));
}

// The application has too many questions, so nothing is asked for a moment, and the bar is not lost.
#[test]
fn a_question_without_room_is_asked_a_bit_later() {
    let now = Instant::now();
    let mut bars = ProgressWatch::default();
    bars.ask_later(object(1), now);
    assert_eq!(bars.next_bar(now), None);
    let later = now + PAUSE_WITHOUT_ROOM;
    assert_eq!(bars.next_bar(later), Some(object(1)));
    assert_eq!(bars.next_bar(later), None);
}

// The voice had no place: the end is told later, and a value in the middle is not.
#[test]
fn only_an_end_that_was_not_said_is_told_later() {
    let base = Instant::now();
    for (percent, asked) in [(100.0, Some(object(1))), (40.0, None)] {
        let mut bars = ProgressWatch::default();
        let update = value(base, (0, 1, percent));
        assert!(bars.admit(update));
        bars.put_off(update.object, update.percent);
        assert_eq!(bars.next_bar(base), asked);
        // it does not count as said
        assert!(bars.admit(update));
    }
}

#[test]
fn nothing_is_left_of_the_bars_of_a_lost_connection() {
    let base = Instant::now();
    let mut bars = ProgressWatch::default();
    assert!(bars.admit(value(base, (0, 1, 30.0))));
    assert!(!bars.admit(value(base, (1, 2, 100.0))));
    bars.enqueue(object(3));
    bars.clear();
    assert_eq!(bars.next_bar(base + START), None);
    assert!(bars.admit(value(base, (1, 1, 31.0))));
}

// The end of a bar is asked again when its answer does not come, because the bar does not change any more.
#[test]
fn an_end_without_an_answer_is_asked_again() {
    let base = Instant::now() + START;
    let mut bars = ProgressWatch::default();
    assert!(bars.admit(value(base, (0, 1, 10.0))));
    // too close to the phrase before, so it waits
    assert!(!bars.admit(value(base, (1, 2, 100.0))));
    let mut now = base + Duration::from_secs(5);
    for _ in 0..MOST_QUESTIONS {
        assert_eq!(bars.next_bar(now), Some(object(2)));
        bars.note_unanswered(object(2), now);
        now += PAUSE_WITHOUT_ROOM;
    }
    assert_eq!(bars.next_bar(now), None);
    // a bar that only changed has another change after it
    bars.enqueue(object(3));
    assert_eq!(bars.next_bar(now), Some(object(3)));
    bars.note_unanswered(object(3), now);
    assert_eq!(bars.next_bar(now + PAUSE_WITHOUT_ROOM), None);
}

// The bars that change fill their places, and the end that had no room for its question keeps its own.
#[test]
fn an_end_without_room_goes_back_to_its_own_place() {
    let start = Instant::now();
    let bar = |id| ObjectId::new(id).unwrap();
    let mut watch = ProgressWatch::default();
    assert!(watch.admit(value(start, (0, 1, 50.0))) && !watch.admit(value(start, (0, 2, 100.0))));
    for id in 100..116 {
        watch.enqueue(bar(id));
    }
    let mut now = start + PHRASE_GAP;
    assert_eq!(watch.next_bar(now), Some(bar(100)));
    watch.enqueue(bar(100));
    for _ in 0..2 {
        assert_eq!(watch.next_bar(now), Some(bar(2)));
        watch.ask_later(bar(2), now);
        assert_eq!(watch.next_bar(now), None);
        now += PAUSE_WITHOUT_ROOM;
    }
    // a question that is not answered leaves it between the changes too
    assert_eq!(watch.next_bar(now), Some(bar(2)));
    watch.note_unanswered(bar(2), now);
    now += PAUSE_WITHOUT_ROOM;
    assert_eq!(watch.next_bar(now), Some(bar(101)));
    assert_eq!(watch.next_bar(now), Some(bar(2)));
}
