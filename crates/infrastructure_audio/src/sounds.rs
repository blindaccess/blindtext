//! Small bank of own signals for the reader's announcements.

use std::collections::TryReserveError;

const SOUNDS: [(&str, u32, u32); 12] = [
    ("inicio", 660, 90),
    ("fin", 880, 80),
    ("error", 330, 160),
    ("limite", 440, 120),
    ("espera", 550, 200),
    ("ortografia", 1_175, 80),
    (SOUND_PROGRESS_LOW, 700, 80),
    (SOUND_PROGRESS_MIDDLE, 900, 80),
    (SOUND_PROGRESS_HIGH, 1_075, 80),
    (SOUND_WEB_NAVIGATION, 1_000, 80),
    (SOUND_WEB_FOCUS, 500, 80),
    (SOUND_CAPITAL, 1_500, 80),
];
/// Name of the tone that marks entry into a word with a spelling error.
pub const SOUND_SPELLING: &str = "ortografia";
/// Progress signals with low, medium and high pitches.
pub const SOUND_PROGRESS_LOW: &str = "progress-low";
pub const SOUND_PROGRESS_MIDDLE: &str = "progress-middle";
pub const SOUND_PROGRESS_HIGH: &str = "progress-high";
/// Web navigation and application focus signals.
pub const SOUND_WEB_NAVIGATION: &str = "web-navigation";
pub const SOUND_WEB_FOCUS: &str = "web-focus";
/// Short high tone before a capital letter spoken alone (decision 0108).
pub const SOUND_CAPITAL: &str = "capital";
const ATTACK_MILLISECONDS: u32 = 8;
const VOLUME_PEAK: f64 = 0.12;

/// Errors when validating or allocating the sound bank.
#[derive(Debug, thiserror::Error)]
pub enum ErrorSounds {
    #[error("audio.frecuencia_sonidos_invalida")]
    FrequencyInvalidates,
    #[error("audio.dimension_sonido_invalida")]
    DimensionInvalidates,
    #[error("audio.reserva_sonidos")]
    Reserve(#[source] TryReserveError),
}

/// Signals generated once during initialization and lent to the caller.
pub struct BenchmarkSounds {
    frequency: u32,
    samples: [Vec<f32>; SOUNDS.len()],
}

impl BenchmarkSounds {
    /// Generates the short tones of the bank, without files or allocations when they are queried.
    ///
    /// # Errors
    /// Rejects frequencies outside 8000..=192000 or a failed allocation.
    pub fn new_instance(frequency: u32) -> Result<Self, ErrorSounds> {
        if !(8_000..=192_000).contains(&frequency) {
            return Err(ErrorSounds::FrequencyInvalidates);
        }

        let mut benchmark: [Vec<f32>; SOUNDS.len()] = std::array::from_fn(|_| Vec::new());
        for (index_sound, (_, tone, duration_ms)) in SOUNDS.iter().enumerate() {
            let quantity = (u64::from(frequency) * u64::from(*duration_ms) + 500) / 1000;
            let quantity =
                u32::try_from(quantity).map_err(|_| ErrorSounds::DimensionInvalidates)?;
            let amount_usize =
                usize::try_from(quantity).map_err(|_| ErrorSounds::DimensionInvalidates)?;
            let mut samples = Vec::new();
            samples
                .try_reserve_exact(amount_usize)
                .map_err(ErrorSounds::Reserve)?;

            let attack = (frequency * ATTACK_MILLISECONDS / 1000).max(1);
            let increment = std::f64::consts::TAU * f64::from(*tone) / f64::from(frequency);
            let mut phase = 0.0_f64;
            for item_index in 0..quantity {
                let remaining = quantity - 1 - item_index;
                let input_entry = f64::from(item_index.min(attack)) / f64::from(attack);
                let output_result = f64::from(remaining.min(attack)) / f64::from(attack);
                let envelope = input_entry.min(output_result).min(1.0);
                #[allow(clippy::cast_possible_truncation)]
                let demonstration = (phase.sin() * envelope * VOLUME_PEAK) as f32;
                samples.push(demonstration);
                phase += increment;
            }
            benchmark[index_sound] = samples;
        }

        Ok(Self {
            frequency,
            samples: benchmark,
        })
    }

    /// Sample rate used when generating the signals.
    #[must_use]
    pub const fn frequency(&self) -> u32 {
        self.frequency
    }

    /// Lends the signal by its exact name; does not allocate nor clone samples.
    #[must_use]
    pub fn retrieve_value(&self, object_name: &str) -> Option<&[f32]> {
        let item_index = SOUNDS
            .iter()
            .position(|(identifier, _, _)| *identifier == object_name)?;
        Some(self.samples[item_index].as_slice())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::{BenchmarkSounds, ErrorSounds, SOUNDS};

    #[test]
    fn validates_and_preserves_requested_frequency() {
        for invalidates in [0, 7_999, 192_001, u32::MAX] {
            assert!(matches!(
                BenchmarkSounds::new_instance(invalidates),
                Err(ErrorSounds::FrequencyInvalidates)
            ));
        }
        assert_eq!(
            BenchmarkSounds::new_instance(8_000).unwrap().frequency(),
            8_000
        );
        assert_eq!(
            BenchmarkSounds::new_instance(192_000).unwrap().frequency(),
            192_000
        );
    }

    #[test]
    fn borrows_only_known_names_and_distinct_signals() {
        let benchmark = BenchmarkSounds::new_instance(48_000).unwrap();
        let signals: Vec<_> = SOUNDS
            .iter()
            .map(|(object_name, _, _)| benchmark.retrieve_value(object_name).unwrap())
            .collect();
        assert!(benchmark.retrieve_value("desconocido").is_none());
        for left in 0..signals.len() {
            for right in left + 1..signals.len() {
                assert_ne!(signals[left], signals[right]);
            }
        }
    }

    #[test]
    fn lengths_match_bounded_durations() {
        let benchmark = BenchmarkSounds::new_instance(48_000).unwrap();
        for (object_name, _, duration_ms) in SOUNDS {
            let samples = benchmark.retrieve_value(object_name).unwrap();
            let duration = usize::try_from(duration_ms).unwrap();
            assert_eq!(samples.len(), 48 * duration);
            assert!((80 * 48..=200 * 48).contains(&samples.len()));
        }
    }

    #[test]
    fn endpoints_are_zero_and_finite_samples_do_not_approach_clip() {
        for frequency in [8_000, 48_000, 192_000] {
            let benchmark = BenchmarkSounds::new_instance(frequency).unwrap();
            for (object_name, _, _) in SOUNDS {
                let samples = benchmark.retrieve_value(object_name).unwrap();
                assert_eq!(samples.first(), Some(&0.0));
                assert_eq!(samples.last(), Some(&0.0));
                assert!(
                    samples
                        .iter()
                        .all(|demonstration| demonstration.is_finite())
                );
                assert!(
                    samples
                        .iter()
                        .all(|demonstration| demonstration.abs() <= 0.12)
                );
            }
        }
    }
}
