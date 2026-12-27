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
        let mut beat = self.heartbeat;
        while !beat.is_zero() && beat < self.duration {
            std::thread::sleep(beat.saturating_sub(start.elapsed()));
            meter.measure(phonemes)?;
            beat += self.heartbeat;
        }
        std::thread::sleep(self.duration.saturating_sub(start.elapsed()));
        Ok(Some(start.elapsed()))
    }
}

// Take the rest and its heartbeat from the end of the options.
pub(super) fn read_idle(options: &[OsString]) -> Option<(Idle, &[OsString])> {
    let (heartbeat, options) = read_seconds(options, "--latido-segundos")?;
    let (duration, options) = read_seconds(options, "--reposo-segundos")?;
    let valid = heartbeat.is_zero() || !duration.is_zero();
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
