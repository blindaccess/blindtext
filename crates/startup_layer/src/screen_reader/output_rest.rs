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

    // Say whether the output has to start or rest now. The power is asked for after the silence.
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
        if self.resting || now.duration_since(from) < SILENCE {
            return None;
        }
        let awake = match self.policy {
            PolicyOutputAwake::PluggedIn => self.policy.maintain_awake(power()?),
            policy => policy.maintain_awake(SourceEnergy::Unrecognized),
        };
        self.silent_from = Some(now);
        self.resting = !awake;
        self.resting.then_some(false)
    }
}

// Read the power source on its own thread, because some laptops take long to answer.
#[derive(Default)]
pub(super) struct PowerReading(Option<JoinHandle<SourceEnergy>>);

impl PowerReading {
    // Ask for the source, or return the answer once it is ready.
    pub(super) fn poll(&mut self) -> Option<SourceEnergy> {
        let Some(reading) = self.0.take() else {
            self.0 = thread::Builder::new()
                .name("blindtext-power".into())
                .spawn(|| {
                    infrastructure_system::read_source_energy()
                        .unwrap_or(SourceEnergy::Unrecognized)
                })
                .ok();
            return None;
        };
        if reading.is_finished() {
            return Some(reading.join().unwrap_or(SourceEnergy::Unrecognized));
        }
        self.0 = Some(reading);
        None
    }

    // Drop an answer that would be old by the time of the next silence.
    pub(super) fn forget(&mut self) {
        self.0 = None;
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
