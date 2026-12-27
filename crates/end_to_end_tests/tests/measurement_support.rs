//! The parts of the measurement examples that decide what counts, without a desktop or a voice.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

#[path = "../examples/support/cutoff_trials.rs"]
mod cutoff_trials;
#[path = "../examples/support/ring_capacity.rs"]
mod ring_capacity;

use std::convert::Infallible;
use std::thread;
use std::time::Duration;

use cutoff_trials::{Clock, Waits, distance, report, series, trial};
use ring_capacity::ring_capacity;

const WAITS: Waits = Waits {
    answer: Duration::from_millis(40),
    silence: Duration::from_millis(60),
};

// Press once with a clock that answers at once and another one that takes this long, or never does.
fn press(passive: &Clock, desktop: &Clock, late: Option<Duration>) -> Option<i128> {
    thread::scope(|scope| {
        let answered = trial([passive, desktop], &WAITS, || {
            passive.stamp();
            if let Some(late) = late {
                scope.spawn(move || {
                    thread::sleep(late);
                    desktop.stamp();
                });
            }
            Ok::<_, Infallible>(())
        });
        answered
            .unwrap()
            .map(|[sent, _, desktop]| distance(sent, desktop))
    })
}

// A cut that comes late is not the one of the next press, and one that never comes is not counted.
#[test]
fn each_press_only_gets_its_own_cuts() {
    let (passive, desktop) = (Clock::default(), Clock::default());
    let soon = Some(Duration::from_millis(5));
    assert!(press(&passive, &desktop, soon).unwrap() >= 5_000);
    assert_eq!(press(&passive, &desktop, Some(WAITS.answer * 2)), None);
    assert!(press(&passive, &desktop, soon).unwrap() >= 5_000);
    assert_eq!(press(&passive, &desktop, None), None);
    // the cut of some other key is taken out before anybody counts it
    let before = desktop.count();
    desktop.stamp();
    desktop.keep_first(before);
    assert!(press(&passive, &desktop, soon).unwrap() >= 5_000);
}

// The cut of a press comes when the next one would be pressed, whose own cut never does. The series
// ends before that, instead of giving one to the other.
#[test]
fn a_press_without_its_cuts_ends_the_series() {
    let (passive, desktop) = (Clock::default(), Clock::default());
    let mut pressed = 0;
    let answered = series([&passive, &desktop], &WAITS, 5, || {
        pressed += 1;
        passive.stamp();
        // the one of the third press is still to come when the fourth would be pressed
        if pressed != 3 {
            desktop.stamp();
        }
        Ok::<_, Infallible>(())
    });
    assert_eq!((answered.unwrap().len(), pressed), (2, 3));
}

#[test]
fn a_series_without_samples_is_reported() {
    assert_eq!(report("cut", Vec::new()), "cut: n=0");
    assert_eq!(report("cut", vec![7]), "cut: n=1 p50=7 p95=7 p99=7 us");
}

// Without a finite capacity the measurement would never ask for sound.
#[test]
fn the_ring_has_a_finite_capacity() {
    assert_eq!(ring_capacity(None, 8192.0), Ok(8192.0));
    assert_eq!(ring_capacity(Some("512"), 8192.0), Ok(512.0));
    assert_eq!(ring_capacity(Some("0"), 8192.0), Ok(0.0));
    for refused in ["-inf", "inf", "NaN", "-1e300", "-1", "x"] {
        assert!(ring_capacity(Some(refused), 8192.0).is_err(), "{refused}");
    }
}
