//! One press at a time, so a cut that is late or missing is never taken for the one of another press.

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

    pub(crate) fn count(&self) -> usize {
        self.with(|marks| marks.len())
    }

    /// Forgets the cuts after the first ones, which some other key made.
    pub(crate) fn keep_first(&self, count: usize) {
        self.with(|marks| marks.truncate(count));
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

/// Presses once, and gives when it did and when each clock got its cut. There is nothing if one of
/// them did not get it in time. It only ends in silence, so the next press gets nothing of this one.
pub(crate) fn trial<E>(
    clocks: [&Clock; 2],
    waits: &Waits,
    press: impl FnOnce() -> Result<(), E>,
) -> Result<Option<[Instant; 3]>, E> {
    let before = clocks.map(Clock::count);
    let cuts = || clocks[0].get(before[0]).zip(clocks[1].get(before[1]));
    let sent = Instant::now();
    press()?;
    while cuts().is_none() && sent.elapsed() < waits.answer {
        thread::sleep(Duration::from_millis(1));
    }
    let answered = cuts().map(|(first, second)| [sent, first, second]);
    let mut counts = clocks.map(Clock::count);
    loop {
        thread::sleep(waits.silence);
        let now = clocks.map(Clock::count);
        if now == counts {
            return Ok(answered);
        }
        counts = now;
    }
}

/// Presses until one gets no answer in time, and gives the ones that did. The late cut of that one
/// would pass for the cut of the next, so the series cannot go on.
pub(crate) fn series<E>(
    clocks: [&Clock; 2],
    waits: &Waits,
    presses: usize,
    mut press: impl FnMut() -> Result<(), E>,
) -> Result<Vec<[Instant; 3]>, E> {
    let mut answered = Vec::with_capacity(presses);
    for _ in 0..presses {
        match trial(clocks, waits, &mut press)? {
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

/// The count of a series with its 50th, 95th and 99th percentiles, or that it has nothing.
pub(crate) fn report(name: &str, mut values: Vec<i128>) -> String {
    values.sort_unstable();
    let at = |percent: usize| values.get(values.len() * percent / 100);
    match (at(50), at(95), at(99)) {
        (Some(p50), Some(p95), Some(p99)) => format!(
            "{name}: n={} p50={p50} p95={p95} p99={p99} us",
            values.len()
        ),
        _ => format!("{name}: n=0"),
    }
}
