//! Speed of the reader's voice.

use crate::{DanielaDuration, DanielaSpeed};

/// Words per minute that the reader asks of its voice (decision 0129).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SpeechRate(u16);

impl SpeechRate {
    /// The slowest and the fastest speed of eSpeak without its accelerated mode.
    pub const MINIMUM: u16 = 80;
    pub const MAXIMUM: u16 = 450;
    /// The speed of eSpeak by default, which counts as the own speed of the other voices.
    const USUAL: u16 = 175;

    /// Accepts a speed inside the range, or `None`.
    #[must_use]
    pub const fn new(words_per_minute: u16) -> Option<Self> {
        if words_per_minute >= Self::MINIMUM && words_per_minute <= Self::MAXIMUM {
            return Some(Self(words_per_minute));
        }
        None
    }

    #[must_use]
    pub const fn words_per_minute(self) -> u16 {
        self.0
    }

    /// The same change of speed for a voice that is not measured in words per minute.
    #[must_use]
    pub const fn percentage(self) -> u16 {
        (self.0 * 100 + Self::USUAL / 2) / Self::USUAL
    }

    /// How Daniela reaches a speed above her own.
    ///
    /// Her model gains about 6 % for each 10 % that it is asked for, and stops near 170 %. It
    /// receives half of the increase, and shortening her audio gives the rest.
    #[must_use]
    pub fn for_daniela(self) -> (DanielaSpeed, DanielaDuration) {
        let percentage = self.percentage();
        let shortened = u8::try_from(30 + 7000 / percentage.max(100)).unwrap_or(100);
        (
            DanielaSpeed::from_percentage(percentage.min(percentage.midpoint(100))),
            DanielaDuration::new_item(shortened).unwrap_or_default(),
        )
    }
}

impl From<SpeechRate> for DanielaSpeed {
    fn from(rate: SpeechRate) -> Self {
        Self::from_percentage(rate.percentage())
    }
}

impl Default for SpeechRate {
    fn default() -> Self {
        Self(Self::USUAL)
    }
}

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]

    use super::{DanielaSpeed, SpeechRate};

    #[test]
    fn only_the_speeds_of_the_range_exist() {
        for (speed, valid) in [(79, false), (80, true), (450, true), (451, false)] {
            assert_eq!(SpeechRate::new(speed).is_some(), valid);
        }
        assert_eq!(SpeechRate::default().words_per_minute(), 175);
    }

    // The default changes no voice, and the slowest speed stays inside Daniela's range.
    #[test]
    fn other_voices_change_in_proportion() {
        for (speed, percentage, daniela) in [
            (80, 46, 50),
            (175, 100, 100),
            (375, 214, 214),
            (450, 257, 257),
        ] {
            let rate = SpeechRate::new(speed).unwrap();
            assert_eq!(rate.percentage(), percentage);
            assert_eq!(DanielaSpeed::from(rate).percentage(), daniela);
        }
    }

    // Up to her own speed the model works alone, and above it the audio is shortened too.
    #[test]
    fn daniela_shares_a_fast_speed_between_her_model_and_her_audio() {
        for (speed, model, audio) in [
            (80, 50, 100),
            (140, 80, 100),
            (175, 100, 100),
            (275, 128, 74),
            (375, 157, 62),
            (450, 178, 57),
        ] {
            let (model_speed, duration) = SpeechRate::new(speed).unwrap().for_daniela();
            assert_eq!(
                (model_speed.percentage(), duration.percentage()),
                (model, audio)
            );
        }
    }
}
