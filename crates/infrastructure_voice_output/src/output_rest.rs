//! Let the silent output rest when the setting allows it, and wake it before the next sound.

use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use domain::{PolicyOutputAwake, SourceEnergy};

/// Silence before the rest. Someone who reads with the keyboard rarely stops for so long.
const SILENCE: Duration = Duration::from_secs(10);

// Follow the silence of the reader and remember whether the output rests.
pub(super) struct OutputRest {
    policy: PolicyOutputAwake,
    silent_from: Option<Instant>,
    resting: bool,
}

impl OutputRest {
    // Start with the output awake, as the stream does.
    pub(super) const fn new(policy: PolicyOutputAwake) -> Self {
        Self {
            policy,
            silent_from: None,
            resting: false,
        }
    }

    // Say whether the output has to start or rest now. The power is asked for after the silence, and again
    // while it lasts, because the charger may be plugged in or out.
    pub(super) fn change(
        &mut self,
        sound: bool,
        now: Instant,
        power: impl FnOnce() -> Option<SourceEnergy>,
    ) -> Option<bool> {
        if sound {
            self.silent_from = None;
            return std::mem::take(&mut self.resting).then_some(true);
        }
        let from = *self.silent_from.get_or_insert(now);
        if now.duration_since(from) < SILENCE {
            return None;
        }
        let awake = match self.policy {
            PolicyOutputAwake::PluggedIn => self.policy.maintain_awake(power()?),
            policy => policy.maintain_awake(SourceEnergy::Unrecognized),
        };
        self.silent_from = Some(now);
        let is_change = awake == self.resting;
        self.resting = !awake;
        is_change.then_some(awake)
    }
}

// Read the power source on its own thread, because some laptops take long to answer.
pub(super) struct PowerReading {
    read: fn() -> SourceEnergy,
    pending: Option<JoinHandle<SourceEnergy>>,
    /// A sound came while it was read, so its answer is of an earlier silence.
    stale: bool,
}

impl PowerReading {
    pub(super) const fn new(read: fn() -> SourceEnergy) -> Self {
        Self {
            read,
            pending: None,
            stale: false,
        }
    }

    // Ask for the source, or return the answer once it is ready.
    pub(super) fn poll(&mut self) -> Option<SourceEnergy> {
        self.poll_with(self.read)
    }

    // The same, with the reading given; only one runs at a time.
    fn poll_with(
        &mut self,
        read: impl FnOnce() -> SourceEnergy + Send + 'static,
    ) -> Option<SourceEnergy> {
        let Some(reading) = self.pending.take() else {
            self.pending = thread::Builder::new()
                .name("blindtext-power".into())
                .spawn(read)
                .ok();
            return None;
        };
        if !reading.is_finished() {
            self.pending = Some(reading);
            return None;
        }
        let source = reading.join().unwrap_or(SourceEnergy::Unrecognized);
        (!std::mem::take(&mut self.stale)).then_some(source)
    }

    // Mark as old the answer on its way; its thread is kept until it ends.
    pub(super) fn forget(&mut self) {
        self.stale = self.pending.is_some();
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // Drive the policy with a silence of so many seconds and a known power source.
    fn silence(
        rest: &mut OutputRest,
        start: Instant,
        seconds: u64,
        power: SourceEnergy,
    ) -> Vec<bool> {
        (0..=seconds)
            .filter_map(|second| {
                rest.change(false, start + Duration::from_secs(second), || Some(power))
            })
            .collect()
    }

    // The setting decides whether a long silence stops the output, and only once.
    #[test]
    fn rests_as_the_setting_says() {
        use PolicyOutputAwake::{Always, Never, PluggedIn};
        use SourceEnergy::{Battery, External, Unrecognized};
        for (policy, power, rests) in [
            (Always, Battery, false),
            (PluggedIn, External, false),
            (PluggedIn, Unrecognized, false),
            (PluggedIn, Battery, true),
            (Never, External, true),
        ] {
            let mut rest = OutputRest::new(policy);
            let start = Instant::now();
            assert_eq!(silence(&mut rest, start, 9, power), [] as [bool; 0]);
            let later = start + Duration::from_secs(10);
            let changes = silence(&mut rest, later, 60, power);
            assert_eq!(
                changes,
                vec![false; usize::from(rests)],
                "{policy:?} {power:?}"
            );
        }
    }

    // The charger is plugged in while nothing sounds: the output wakes once, before the next sound.
    #[test]
    fn plugging_in_wakes_the_silent_output() {
        let mut rest = OutputRest::new(PolicyOutputAwake::PluggedIn);
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let (battery, external) = (SourceEnergy::Battery, SourceEnergy::External);
        assert_eq!(silence(&mut rest, start, 30, battery), [false]);
        assert_eq!(silence(&mut rest, after(31), 30, external), [true]);
        assert_eq!(rest.change(true, after(62), || Some(external)), None);
        assert_eq!(silence(&mut rest, after(63), 30, battery), [false]);
    }

    // A sound wakes a resting output once, and starts the count of the silence again.
    #[test]
    fn a_sound_wakes_the_output() {
        let mut rest = OutputRest::new(PolicyOutputAwake::Never);
        let start = Instant::now();
        let power = || Some(SourceEnergy::Unrecognized);
        assert_eq!(rest.change(true, start, power), None);
        assert_eq!(
            silence(&mut rest, start, 10, SourceEnergy::Battery),
            [false]
        );
        let later = start + Duration::from_secs(30);
        assert_eq!(rest.change(true, later, power), Some(true));
        assert_eq!(rest.change(true, later, power), None);
        assert_eq!(
            silence(&mut rest, later, 10, SourceEnergy::Battery),
            [false]
        );
    }

    // A reading that does not end is not doubled, and its late answer is not used.
    #[test]
    fn a_slow_reading_is_kept_alone_and_its_answer_dropped() {
        let (release, held) = std::sync::mpsc::channel::<()>();
        let mut power = PowerReading::new(|| SourceEnergy::Unrecognized);
        let slow = move || {
            let _ = held.recv();
            SourceEnergy::Battery
        };
        assert_eq!(power.poll_with(slow), None);
        for _ in 0..3 {
            power.forget();
            let again = || panic!("a second reading was started");
            assert_eq!(power.poll_with(again), None);
        }
        assert!(release.send(()).is_ok(), "the first reading was lost");
        while power
            .pending
            .as_ref()
            .is_some_and(|read| !read.is_finished())
        {
            thread::yield_now();
        }
        assert_eq!(power.poll_with(|| SourceEnergy::External), None);
        assert!(power.pending.is_none() && !power.stale);
    }

    // The output does not rest while the power source is unknown.
    #[test]
    fn waits_for_the_power_source() {
        let mut rest = OutputRest::new(PolicyOutputAwake::PluggedIn);
        let start = Instant::now();
        let later = start + SILENCE;
        assert_eq!(rest.change(false, start, || None), None);
        assert_eq!(rest.change(false, later, || None), None);
        let battery = || Some(SourceEnergy::Battery);
        assert_eq!(rest.change(false, later, battery), Some(false));
    }
}
