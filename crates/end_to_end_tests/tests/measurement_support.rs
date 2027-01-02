//! The parts of the measurement examples that decide what counts, without a desktop or a voice.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

#[path = "../examples/support/consumer_hold.rs"]
mod consumer_hold;
#[path = "../examples/support/cutoff_trials.rs"]
mod cutoff_trials;
#[path = "../examples/support/ring_capacity.rs"]
mod ring_capacity;

#[path = "../examples/support/retry_until.rs"]
mod retry_until;

use std::cell::Cell;
use std::convert::Infallible;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use cutoff_trials::{
    Clock, MOST_PRESSES, Waits, distance, presses_of, report, series, trial_with, while_active,
};
use retry_until::{ROOM, empty_by};
use ring_capacity::ring_capacity;

const WAITS: Waits = Waits {
    answer: Duration::from_millis(40),
    silence: Duration::from_millis(60),
};

// Press once with a clock that answers at once and another one that takes this long, or never does. The time
// is of the test, and a thread that is held for a while changes nothing.
fn press(passive: &Clock, desktop: &Clock, late: Option<Duration>) -> Option<i128> {
    let time = Cell::new(Instant::now());
    let answered = trial_with(
        [passive, desktop],
        &WAITS,
        || {
            thread::sleep(Duration::from_millis(1));
            passive.stamp_at(time.get());
            if let Some(late) = late {
                desktop.stamp_at(time.get() + late);
            }
            Ok::<_, Infallible>(())
        },
        || time.get(),
        |rest| time.set(time.get() + rest),
    );
    answered
        .unwrap()
        .map(|[sent, _, desktop]| distance(sent, desktop))
}

// A key that somebody holds down does not keep the measurement waiting for ever. One that is released
// leaves the answer as good. The time is of the test, so the load of the computer changes nothing.
#[test]
fn a_noise_without_end_is_an_error() {
    for (noisy_rests, is_answered) in [(u32::MAX, false), (3, true)] {
        let (passive, desktop) = (Clock::default(), Clock::default());
        let time = Cell::new(Instant::now());
        let mut rests = 0;
        let answered = trial_with(
            [&passive, &desktop],
            &WAITS,
            || {
                passive.stamp_at(time.get());
                desktop.stamp_at(time.get());
                Ok::<_, Infallible>(())
            },
            || time.get(),
            |rest| {
                // a limit that is lost fails instead of hanging
                assert!(rests < 100, "the noise has no limit");
                if rests < noisy_rests {
                    desktop.stamp_at(time.get());
                }
                rests += 1;
                time.set(time.get() + rest);
            },
        );
        assert_eq!(answered.unwrap().is_some(), is_answered);
        assert!(rests > 3);
    }
}

// A cut that comes late is not the one of the next press, and one that never comes is not counted.
#[test]
fn each_press_only_gets_its_own_cuts() {
    let (passive, desktop) = (Clock::default(), Clock::default());
    let soon = Some(Duration::from_millis(5));
    assert!(press(&passive, &desktop, soon).unwrap() >= 5_000);
    assert_eq!(press(&passive, &desktop, Some(WAITS.answer * 2)), None);
    let just_late = WAITS.answer + Duration::from_millis(1);
    assert_eq!(press(&passive, &desktop, Some(WAITS.answer)), Some(40_000));
    assert_eq!(press(&passive, &desktop, Some(just_late)), None);
    assert!(press(&passive, &desktop, soon).unwrap() >= 5_000);
    assert_eq!(press(&passive, &desktop, None), None);
    // the cut of some other key is never seen by anybody who counts
    let heard = Clock::default();
    let before = desktop.count();
    heard.stamp();
    assert_eq!(desktop.count(), before);
    desktop.take_from(&heard, false);
    assert_eq!((desktop.count(), heard.count()), (before, 0));
    heard.stamp();
    desktop.take_from(&heard, true);
    assert_eq!((desktop.count(), heard.count()), (before + 1, 0));
}

// The callback gives silence while the consumption is held, and says that it has.
#[test]
fn a_held_consumer_is_confirmed_by_its_callback() {
    let hold = consumer_hold::ConsumerHold::default();
    assert!(!hold.keeps_silent());
    let before = hold.hold();
    assert!(!hold.is_confirmed(before));
    assert!(hold.keeps_silent());
    assert!(hold.is_confirmed(before));
    hold.release();
    assert!(!hold.keeps_silent());
}

// The cut of a press comes when the next one would be pressed, whose own cut never does. The series
// ends before that, instead of giving one to the other.
#[test]
fn a_press_without_its_cuts_ends_the_series() {
    let (passive, desktop) = (Clock::default(), Clock::default());
    let time = Cell::new(Instant::now());
    let mut pressed = 0;
    let mut press = || {
        pressed += 1;
        passive.stamp_at(time.get());
        // the one of the third press is still to come when the fourth would be pressed
        if pressed != 3 {
            desktop.stamp_at(time.get());
        }
        Ok::<_, Infallible>(())
    };
    let answered = series(5, || {
        trial_with(
            [&passive, &desktop],
            &WAITS,
            &mut press,
            || time.get(),
            |rest| time.set(time.get() + rest),
        )
    });
    assert_eq!((answered.unwrap().len(), pressed), (2, 3));
}

#[test]
fn a_series_without_samples_is_reported() {
    assert_eq!(report("cut", Vec::new()), "cut: n=0");
    assert_eq!(report("cut", vec![7]), "cut: n=1 p50=7 p95=7 p99=7 us");
}

// Each percentile is the value of its rank, as in the latency of the reader, and a gain can be less
// than nothing.
#[test]
fn the_percentiles_are_of_the_nearest_rank() {
    let hundred = (1..=100).rev().collect();
    assert_eq!(report("cut", hundred), "cut: n=100 p50=50 p95=95 p99=99 us");
    let twenty = (-19..=0).collect();
    assert_eq!(report("cut", twenty), "cut: n=20 p50=-10 p95=-1 p99=0 us");
}

// A count that measures nothing, or that nobody can wait for, is told before touching a device.
#[test]
fn the_count_of_presses_has_limits() {
    let most = MOST_PRESSES.to_string();
    assert_eq!(presses_of("1"), Ok(1));
    assert_eq!(presses_of(&most), Ok(MOST_PRESSES));
    let (over, huge) = ((MOST_PRESSES + 1).to_string(), usize::MAX.to_string());
    for refused in ["0", "-1", "x", "", over.as_str(), huge.as_str()] {
        assert!(presses_of(refused).is_err(), "{refused}");
    }
}

// The readers wait for the typing to end, and a typing that panics has ended too.
#[test]
fn the_readers_end_with_a_typing_that_panics() {
    let (ended, all_ended) = mpsc::channel();
    thread::spawn(move || {
        let active = AtomicBool::new(true);
        let typed = thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    while active.load(Ordering::Acquire) {
                        thread::park_timeout(Duration::from_millis(1));
                    }
                });
            }
            let typing = scope.spawn(while_active(&active, || panic!("the first press")));
            typing.join()
        });
        ended.send(typed.is_err())
    });
    assert_eq!(all_ended.recv_timeout(Duration::from_secs(10)), Ok(true));
}

// The thread of the typing could not start, and nobody waits for it.
#[test]
fn a_typing_that_never_runs_ends_too() {
    let active = AtomicBool::new(true);
    let typing = while_active(&active, || ());
    assert!(active.load(Ordering::Acquire));
    drop(typing);
    assert!(!active.load(Ordering::Acquire));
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

// A device that always says that it is ready, and never takes anything, does not hold the trial. The
// clock is of the test, so the load of the computer changes nothing.
#[test]
fn a_device_that_takes_nothing_ends_in_its_time() {
    let room = Duration::from_millis(50);
    // one rest that lasts too long, or several that fit in the room
    for (rest, expected) in [(51, 1), (10, 5)] {
        let start = Instant::now();
        let time = Cell::new(start);
        let mut attempts = 0;
        let ended = empty_by(
            || time.get(),
            &mut attempts,
            room,
            |attempts| {
                *attempts += 1;
                // a limit that is lost fails instead of hanging
                if *attempts > 100 {
                    return Err(io::Error::from(io::ErrorKind::BrokenPipe));
                }
                Ok(false)
            },
            |_, limit| {
                assert_eq!(limit, start + room);
                time.set(time.get() + Duration::from_millis(rest));
                Ok(())
            },
        );
        assert_eq!(ended.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert_eq!(attempts, expected);
    }
}

// It ends as soon as the device has room.
#[test]
fn a_device_with_room_ends_the_sending() {
    let time = Instant::now();
    let (mut attempts, mut rests) = (0, 0);
    let ended = empty_by(
        || time,
        &mut attempts,
        ROOM,
        |attempts| {
            *attempts += 1;
            Ok::<_, io::Error>(*attempts == 3)
        },
        |_, limit| {
            rests += 1;
            assert_eq!(limit, time + ROOM);
            Ok(())
        },
    );
    assert!(ended.is_ok());
    assert_eq!((attempts, rests), (3, 2));
}
