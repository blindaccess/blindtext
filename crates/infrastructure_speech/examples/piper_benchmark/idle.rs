//! Rest before each observation, with an optional warming heartbeat.

use std::ffi::OsString;
use std::time::{Duration, Instant};

use super::execution::read_integer;
use super::measurement::{ErrorMeasurement, MeterPiper};

const MAXIMUM_SECONDS: usize = 60;

#[derive(Clone, Copy, Default)]
pub(super) struct Idle {
    pub(super) duration: Duration,
    pub(super) heartbeat: Duration,
}

impl Idle {
    // Rest, synthesizing a short phrase at each heartbeat before the end.
    pub(super) fn wait(
        self,
        meter: &mut MeterPiper<'_>,
        phonemes: &str,
    ) -> Result<Option<Duration>, ErrorMeasurement> {
        if self.duration.is_zero() {
            return Ok(None);
        }
        let start = Instant::now();
        let clock = || start.elapsed();
        let rested = self.rest(clock, std::thread::sleep, || {
            meter.measure(phonemes).map(drop)
        })?;
        rested.map(Some).ok_or(ErrorMeasurement::NoHeartbeat)
    }

    // Rest with the clock, the sleep and the heartbeat given. The beats that a slow one has left behind are
    // not made up for, and a rest that lost all of them gives nothing.
    fn rest<E>(
        self,
        clock: impl Fn() -> Duration,
        sleep: impl Fn(Duration),
        mut beat: impl FnMut() -> Result<(), E>,
    ) -> Result<Option<Duration>, E> {
        let mut next = self.heartbeat;
        let mut is_warm = next.is_zero();
        while !next.is_zero() && next < self.duration {
            sleep(next.saturating_sub(clock()));
            if clock() >= self.duration {
                break;
            }
            beat()?;
            is_warm = true;
            while next <= clock() {
                next += self.heartbeat;
            }
        }
        sleep(self.duration.saturating_sub(clock()));
        Ok(is_warm.then(&clock))
    }
}

// Take the rest and its heartbeat from the end of the options.
pub(super) fn read_idle(options: &[OsString]) -> Option<(Idle, &[OsString])> {
    let (heartbeat, options) = read_seconds(options, "--heartbeat-seconds")?;
    let (duration, options) = read_seconds(options, "--rest-seconds")?;
    // a beat at the end of the rest, or after it, would never come
    let valid = heartbeat.is_zero() || heartbeat < duration;
    valid.then_some((
        Idle {
            duration,
            heartbeat,
        },
        options,
    ))
}

// Read one trailing option, or zero when it is absent.
fn read_seconds<'a>(options: &'a [OsString], name: &str) -> Option<(Duration, &'a [OsString])> {
    let [remainder @ .., option, value] = options else {
        return Some((Duration::ZERO, options));
    };
    if option != name {
        return Some((Duration::ZERO, options));
    }
    let seconds = read_integer(value.to_str()?, MAXIMUM_SECONDS).filter(|&seconds| seconds > 0)?;
    Some((Duration::from_secs(seconds as u64), remainder))
}

#[cfg(test)]
mod test_suite {
    use std::cell::Cell;
    use std::convert::Infallible;

    use super::*;

    // Only a beat that fits in the rest can be asked for.
    #[test]
    fn a_beat_has_to_come_before_the_end() {
        for (heartbeat, is_possible) in [("1", true), ("2", false), ("3", false)] {
            let options = ["--rest-seconds", "2", "--heartbeat-seconds", heartbeat];
            let options = options.map(OsString::from);
            assert_eq!(read_idle(&options).is_some(), is_possible, "{heartbeat}");
        }
    }

    // A beat that takes the whole rest is the last one, and a slow one takes the place of the next ones.
    #[test]
    fn late_beats_are_left_out() {
        for (cost, beats, rested) in [(5_000, 1, 6_000), (1_500, 2, 5_000), (10, 4, 5_000)] {
            let now = Cell::new(Duration::ZERO);
            let advance = |time| now.set(now.get() + time);
            let count = Cell::new(0);
            let idle = Idle {
                duration: Duration::from_secs(5),
                heartbeat: Duration::from_secs(1),
            };
            let beat = || {
                count.set(count.get() + 1);
                advance(Duration::from_millis(cost));
                Ok::<_, Infallible>(())
            };
            let Ok(total) = idle.rest(|| now.get(), advance, beat);
            let total = total.unwrap_or_default();
            assert_eq!(count.get(), beats, "{cost}");
            assert_eq!(total, Duration::from_millis(rested), "{cost}");
        }
    }

    // A computer that wakes up after the whole rest does not work any more.
    #[test]
    fn no_beat_comes_after_the_rest() {
        let now = Cell::new(Duration::ZERO);
        let idle = Idle {
            duration: Duration::from_secs(5),
            heartbeat: Duration::from_secs(1),
        };
        let sleep = |time| now.set(now.get() + time + Duration::from_secs(9));
        let rested = idle.rest(|| now.get(), sleep, || Err("a beat after the end"));
        assert_eq!(rested, Ok(None));
    }
}
