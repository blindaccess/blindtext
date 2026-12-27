//! Initial-silence trimming of a synthesis, without allocating memory.
//!
//! eSpeak delivers a prefix of zeros before the first sample with signal (about 859 samples, 39 ms
//! at 22,050 Hz, with the test phrase of the 2026-11-16 measurement). That prefix travels through
//! the audio ring and is heard as a wait. The trimming omits it on the voice thread.
//!
//! The rule is exact and uses no threshold: per order, only `i16` samples equal to zero are
//! omitted, up to the first non-zero one; from that sample on, everything is kept, including
//! interior and final zeros and the ±1 samples. The state lives in one value per order: a new order
//! starts with a new one and searches again. The search crosses whole chunks of silence, which are
//! omitted entirely without being published.

/// The trimming state of an order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TrimSilenceInitial {
    /// No non-zero sample has appeared yet: whatever zeros arrive are omitted.
    searching: bool,
}

impl TrimSilenceInitial {
    /// The trimming of a new order: it omits the initial silence.
    #[must_use]
    pub const fn on() -> Self {
        Self { searching: true }
    }

    /// Omits nothing: returns each chunk as it arrives.
    #[must_use]
    pub const fn inactive() -> Self {
        Self { searching: false }
    }

    /// Trimming enabled or disabled according to `activado`.
    #[must_use]
    pub const fn according_to(on: bool) -> Self {
        if on { Self::on() } else { Self::inactive() }
    }

    /// `true` while no non-zero sample has been seen.
    #[must_use]
    pub const fn searching(&self) -> bool {
        self.searching
    }

    /// Returns what is left of the chunk: empty if it was all initial silence, or the suffix from
    /// the first non-zero sample. It does not copy or allocate: it is a portion of `muestras`.
    pub fn crop<'a>(&mut self, samples: &'a [i16]) -> &'a [i16] {
        if !self.searching {
            return samples;
        }
        let omitted_items = samples
            .iter()
            .take_while(|demonstration| **demonstration == 0)
            .count();
        if omitted_items < samples.len() {
            self.searching = false;
        }
        &samples[omitted_items..]
    }
}

#[cfg(test)]
mod test_suite {
    use super::TrimSilenceInitial;

    #[test]
    fn all_silent_chunk_is_skipped_and_search_continues() {
        let mut clipping = TrimSilenceInitial::on();
        assert_eq!(clipping.crop(&[0; 300]), &[] as &[i16]);
        assert!(clipping.searching());
    }

    #[test]
    fn split_silence_is_trimmed_until_first_sample() {
        let mut clipping = TrimSilenceInitial::on();
        assert_eq!(clipping.crop(&[0, 0, 0]), &[] as &[i16]);
        assert_eq!(clipping.crop(&[]), &[] as &[i16]);
        assert_eq!(clipping.crop(&[0, 0]), &[] as &[i16]);
        assert!(clipping.searching());
        assert_eq!(clipping.crop(&[0, 0, 7, 0, 5]), &[7, 0, 5]);
        assert!(!clipping.searching());
    }

    #[test]
    fn samples_of_one_and_minus_one_are_not_silence() {
        let mut clipping = TrimSilenceInitial::on();
        assert_eq!(clipping.crop(&[0, 0, 1, 0]), &[1, 0]);
        let mut clipping = TrimSilenceInitial::on();
        assert_eq!(clipping.crop(&[0, -1, 2]), &[-1, 2]);
        let mut clipping = TrimSilenceInitial::on();
        assert_eq!(clipping.crop(&[i16::MIN, 0]), &[i16::MIN, 0]);
    }

    #[test]
    fn preserves_internal_and_trailing_zeros() {
        let mut clipping = TrimSilenceInitial::on();
        assert_eq!(clipping.crop(&[0, 3, 0, 0, 4, 0, 0]), &[3, 0, 0, 4, 0, 0]);
        // It no longer searches: a later run of zeros passes through whole.
        assert_eq!(clipping.crop(&[0, 0, 0]), &[0, 0, 0]);
        assert_eq!(clipping.crop(&[0, 9]), &[0, 9]);
    }

    #[test]
    fn new_command_resets_state() {
        let mut first_entry = TrimSilenceInitial::on();
        assert_eq!(first_entry.crop(&[0, 0, 5]), &[5]);
        assert!(!first_entry.searching());
        let mut second_entry = TrimSilenceInitial::on();
        assert!(second_entry.searching());
        assert_eq!(second_entry.crop(&[0, 0, 6]), &[6]);
    }

    #[test]
    fn disabled_voice_skips_nothing() {
        let mut clipping = TrimSilenceInitial::inactive();
        assert_eq!(clipping.crop(&[0, 0, 5, 0]), &[0, 0, 5, 0]);
        assert_eq!(clipping.crop(&[0; 4]), &[0; 4]);
        assert_eq!(
            TrimSilenceInitial::according_to(true),
            TrimSilenceInitial::on()
        );
        assert_eq!(
            TrimSilenceInitial::according_to(false),
            TrimSilenceInitial::inactive()
        );
    }
}
