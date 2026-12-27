//! The eSpeak engine configuration: memory and work limits, and the PCM policy.

use std::time::Duration;

use super::ErrorEngineSpeech;

/// Memory and work limits per read; they are validated before creating threads.
#[derive(Debug, Clone, Copy)]
pub struct ConfigurationEspeak {
    pub orders: usize,
    pub blocks_pcm: usize,
    pub readings_per_call: usize,
    /// Lack of progress that discards the current announcement without closing the engine.
    pub timeout_without_consumer: Duration,
    /// In the voice thread, omits the exactly-zero samples at the start of each synthesis (eSpeak
    /// delivers about 39 ms of silence before the first consonant); the rest of the audio, interior
    /// zeros included, stays intact. See `RecorteSilencioInicial`.
    pub trim_silence_initial: bool,
    /// In the voice thread, omits the exactly-zero samples at the end of each synthesis (eSpeak
    /// delivers about 301 ms) and keeps only the minimum pause `pausa_final`; the signal is not
    /// touched. See `RecorteSilencioFinal`.
    pub trim_silence_final: bool,
    /// Minimum silent pause kept at the end of each synthesis.
    pub pause_final: Duration,
    /// Cap on each run of exact silence that follows a sample with signal (eSpeak's clause pause at
    /// each comma, about 160 ms); `None` keeps the natural pause. See
    /// `RecorteSilencioFinal::con_maximo_interior` and decision 0059.
    pub pause_maximum: Option<Duration>,
}

impl Default for ConfigurationEspeak {
    fn default() -> Self {
        Self {
            orders: 16,
            blocks_pcm: 64,
            readings_per_call: 64,
            timeout_without_consumer: Duration::from_secs(2),
            trim_silence_initial: true,
            trim_silence_final: true,
            // By default the whole tail is taken: the goal of the point is latency, and the loop's
            // delivery gap already separates the parts; it can be raised with --pausa-final-ms
            pause_final: Duration::ZERO,
            pause_maximum: None,
        }
    }
}

impl ConfigurationEspeak {
    pub(super) fn validate_value(self) -> Result<Self, ErrorEngineSpeech> {
        if self.orders == 0
            || self.blocks_pcm == 0
            || !(1..=4096).contains(&self.readings_per_call)
            || self.timeout_without_consumer.is_zero()
            || self.timeout_without_consumer > Duration::from_secs(60)
            || self.pause_final > Duration::from_secs(2)
            || !self.pause_maximum_validates()
        {
            return Err(ErrorEngineSpeech::Configuration);
        }
        Ok(self)
    }

    /// The maximum pause, if requested, ranges from 10 ms to 2 s.
    fn pause_maximum_validates(self) -> bool {
        self.pause_maximum.is_none_or(|maximum_limit| {
            (Duration::from_millis(10)..=Duration::from_secs(2)).contains(&maximum_limit)
        })
    }
}

#[cfg(test)]
mod test_suite {
    use std::time::Duration;

    use super::ConfigurationEspeak;

    #[test]
    fn default_trims_both_silences_without_leaving_pause() {
        let configuration = ConfigurationEspeak::default();
        assert!(configuration.trim_silence_initial);
        assert!(configuration.trim_silence_final);
        assert!(configuration.pause_final.is_zero());
        assert!(configuration.validate_value().is_ok());
    }

    #[test]
    fn validates_final_pause_up_to_two_seconds() {
        let configuration = ConfigurationEspeak {
            pause_final: Duration::from_secs(2),
            ..ConfigurationEspeak::default()
        };
        assert!(configuration.validate_value().is_ok());
        let configuration = ConfigurationEspeak {
            pause_final: Duration::from_millis(2001),
            ..ConfigurationEspeak::default()
        };
        assert!(configuration.validate_value().is_err());
    }

    #[test]
    fn optional_maximum_pause_accepts_10_ms_through_2_seconds() {
        assert!(ConfigurationEspeak::default().pause_maximum.is_none());
        for (ms_count, validates) in [
            (9, false),
            (10, true),
            (160, true),
            (2000, true),
            (2001, false),
        ] {
            let configuration = ConfigurationEspeak {
                pause_maximum: Some(Duration::from_millis(ms_count)),
                ..ConfigurationEspeak::default()
            };
            assert_eq!(
                configuration.validate_value().is_ok(),
                validates,
                "{ms_count} ms"
            );
        }
    }
}
