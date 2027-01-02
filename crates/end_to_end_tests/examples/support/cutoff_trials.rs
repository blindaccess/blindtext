//! One press at a time, so a cut that is late or missing is never taken for the one of another press.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// Records when each cut arrives.
#[derive(Clone, Default)]
pub(crate) struct Clock(Arc<Mutex<Vec<Instant>>>);

impl Clock {
    pub(crate) fn stamp(&self) {
        self.with(|marks| marks.push(Instant::now()));
    }

    /// Records a cut at a given instant, for the tests of what counts.
    #[allow(dead_code, reason = "only the tests choose the instant")]
    pub(crate) fn stamp_at(&self, instant: Instant) {
        self.with(|marks| marks.push(instant));
    }

    pub(crate) fn count(&self) -> usize {
        self.with(|marks| marks.len())
    }

    /// Takes what a provisional clock heard, and publishes it only if the expected key made it.
    pub(crate) fn take_from(&self, heard: &Clock, expected: bool) {
        let cuts = heard.with(std::mem::take);
        if expected {
            self.with(|marks| marks.extend(cuts));
        }
    }

    fn get(&self, index: usize) -> Option<Instant> {
        self.with(|marks| marks.get(index).copied())
    }

    fn with<T>(&self, act: impl FnOnce(&mut Vec<Instant>) -> T) -> T {
        act(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// How long a press waits for its cuts, and the silence after which nothing else is coming.
pub(crate) struct Waits {
    pub(crate) answer: Duration,
    pub(crate) silence: Duration,
}

/// More presses than this are a mistake in the order, not a measurement.
pub(crate) const MOST_PRESSES: usize = 100_000;

/// How many presses an argument asks for.
pub(crate) fn presses_of(argument: &str) -> Result<usize, String> {
    let presses = argument.parse().ok();
    presses
        .filter(|presses| (1..=MOST_PRESSES).contains(presses))
        .ok_or_else(|| format!("PRESSES goes from 1 to {MOST_PRESSES}"))
}

/// Says that the typing ended when it is left, also by a panic.
struct Ending<'a>(&'a AtomicBool);

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Gives a typing that lets the readers that look at this mark end, however it did. They also end if
/// nobody can run it, as when there is no room for its thread.
pub(crate) fn while_active<T>(
    active: &AtomicBool,
    typing: impl FnOnce() -> T,
) -> impl FnOnce() -> T {
    let ending = Ending(active);
    move || {
        let _ending = ending;
        typing()
    }
}

/// Something else keeps cutting if the silence takes longer than this.
const LONGEST_NOISE: Duration = Duration::from_secs(2);

// The cuts of a press, if both came between it and its limit, however late anybody looks.
fn in_time(sent: Instant, cuts: (Instant, Instant), answer: Duration) -> Option<[Instant; 3]> {
    let is_in_time = |cut: Instant| cut >= sent && cut.duration_since(sent) <= answer;
    (is_in_time(cuts.0) && is_in_time(cuts.1)).then_some([sent, cuts.0, cuts.1])
}

/// Presses once, and gives when it did and when each clock got its cut. There is nothing if one of
/// them did not get it in time, or if another key goes on cutting. It only ends in silence, so the
/// next press gets nothing of this one.
#[allow(dead_code, reason = "the tests use a time of their own")]
pub(crate) fn trial<E>(
    clocks: [&Clock; 2],
    waits: &Waits,
    press: impl FnOnce() -> Result<(), E>,
) -> Result<Option<[Instant; 3]>, E> {
    trial_with(clocks, waits, press, Instant::now, thread::sleep)
}

/// The same, with another time and another way to wait, for the tests.
pub(crate) fn trial_with<E>(
    clocks: [&Clock; 2],
    waits: &Waits,
    press: impl FnOnce() -> Result<(), E>,
    now: impl Fn() -> Instant,
    mut rest: impl FnMut(Duration),
) -> Result<Option<[Instant; 3]>, E> {
    let before = clocks.map(Clock::count);
    let cuts = || clocks[0].get(before[0]).zip(clocks[1].get(before[1]));
    let sent = now();
    press()?;
    while cuts().is_none() && now().duration_since(sent) < waits.answer {
        rest(Duration::from_millis(1));
    }
    let answered = cuts().and_then(|cuts| in_time(sent, cuts, waits.answer));
    let mut counts = clocks.map(Clock::count);
    let noise = now();
    while now().duration_since(noise) < LONGEST_NOISE.max(waits.silence * 2) {
        rest(waits.silence);
        let heard = clocks.map(Clock::count);
        if heard == counts {
            return Ok(answered);
        }
        counts = heard;
    }
    Ok(None)
}

/// Presses until one gets no answer in time, and gives the ones that did. The late cut of that one
/// would pass for the cut of the next, so the series cannot go on.
pub(crate) fn series<E>(
    presses: usize,
    mut trial: impl FnMut() -> Result<Option<[Instant; 3]>, E>,
) -> Result<Vec<[Instant; 3]>, E> {
    let mut answered = Vec::new();
    for _ in 0..presses {
        match trial()? {
            Some(marks) => answered.push(marks),
            None => break,
        }
    }
    Ok(answered)
}

/// Signed microseconds between two instants.
pub(crate) fn distance(from: Instant, to: Instant) -> i128 {
    let after = to.saturating_duration_since(from).as_micros();
    let before = from.saturating_duration_since(to).as_micros();
    i128::try_from(after).unwrap_or(i128::MAX) - i128::try_from(before).unwrap_or(i128::MAX)
}

/// The count of a series with its 50th, 95th and 99th percentiles by nearest rank, or that it has
/// nothing.
pub(crate) fn report(name: &str, mut values: Vec<i128>) -> String {
    values.sort_unstable();
    let at = |percent: usize| {
        let rank = (values.len() * percent).div_ceil(100);
        values.get(rank.checked_sub(1)?)
    };
    match (at(50), at(95), at(99)) {
        (Some(p50), Some(p95), Some(p99)) => format!(
            "{name}: n={} p50={p50} p95={p95} p99={p99} us",
            values.len()
        ),
        _ => format!("{name}: n=0"),
    }
}
