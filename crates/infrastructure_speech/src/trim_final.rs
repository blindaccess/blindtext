//! Trailing-silence trimming of a synthesis, without allocating memory.
//!
//! The in-process engine ends each synthesis with about 7 ms of exact zeros (measured 2026-11-18 at
//! 22,050 Hz; the file written by the espeak-ng tool adds about 301 ms that the engine does not
//! deliver). The voice thread cannot know whether a run of zeros is the end until the synthesis
//! finishes, so it holds them in a counter and releases them as soon as a sample with signal
//! arrives.
//!
//! When closing the order it leaves the configured minimum pause: if the synthesis brought fewer
//! zeros, it completes them with silence; if it brought more, it discards the excess. That pause
//! separates the parts of a presentation (name, role, status) so the continuation does not start
//! stuck to it.
//!
//! The rule is exact and uses no threshold: only `i16` samples equal to zero are held. No sound is
//! ever lost; interior zeros, those of a pause between words and those of each chunk of a spelling
//! are kept whole. An order with no signal sample leaves no pause. The state lives in one value per
//! order.
//!
//! Maximum interior pause (f10.021, decision 0059): optional; it shortens any run of exact zeros
//! that comes after a signal sample and exceeds the maximum, without allocating memory: the held
//! counter stops growing when it reaches the maximum and the excess is not written. eSpeak's
//! natural run at a comma is about 160 ms, and inter-word pauses are much shorter, so a maximum
//! above them does not touch them. Zeros before the first signal sample are not touched (that
//! belongs to the initial trimming).

/// What to do with a sample that reaches the output.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StepFinal {
    /// It is written now: there is signal and the trimming does not touch it.
    Store,
    /// It is held: it may be part of the trailing silence.
    Retain,
    /// The held zeros must be written first, then the sample.
    ReleaseKey,
}

/// State of the trailing-silence trimming of an order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TrimSilenceFinal {
    active_state: bool,
    /// Zeros held since the last sample with signal.
    pending_items: usize,
    /// Minimum pause left at the end, in samples.
    pause: usize,
    /// Whether the order delivered any non-zero sample.
    there_was_signal: bool,
    /// Cap on a run of zeros after a signal, in samples; `usize::MAX` means no cap.
    greatest: usize,
}

impl TrimSilenceFinal {
    /// Holds nothing: each sample is written as it arrives.
    #[must_use]
    pub const fn inactive() -> Self {
        Self {
            active_state: false,
            pending_items: 0,
            pause: 0,
            there_was_signal: false,
            greatest: usize::MAX,
        }
    }

    /// Trims the trailing silence and leaves `pause_samples` as the tail.
    #[must_use]
    pub const fn trimming(pause_samples: usize) -> Self {
        Self {
            active_state: true,
            pending_items: 0,
            pause: pause_samples,
            there_was_signal: false,
            greatest: usize::MAX,
        }
    }

    /// The trimming enabled with the requested pause, or disabled.
    #[must_use]
    pub const fn according_to(on: bool, pause_samples: usize) -> Self {
        if on {
            Self::trimming(pause_samples)
        } else {
            Self::inactive()
        }
    }

    /// Limits each run of zeros following a signal sample to `maximum_samples` (eSpeak's clause
    /// pause). `None` leaves the natural pause. Works with the final trimming active or not. A
    /// maximum of zero means no cap, so that the separation between words is not eaten.
    #[must_use]
    pub const fn with_maximum_interior(mut self, maximum_samples: Option<usize>) -> Self {
        self.greatest = match maximum_samples {
            Some(samples) if samples > 0 => samples,
            _ => usize::MAX,
        };
        self
    }

    /// How many zeros are held since the last sample with signal.
    #[must_use]
    pub const fn pending_items(&self) -> usize {
        self.pending_items
    }

    /// What to do with `demonstration`. If it returns [`StepFinal::ReleaseKey`], whoever writes must call
    /// [`TrimSilenceFinal::take_pending`] and write those zeros before the sample.
    pub fn receive(&mut self, demonstration: i16) -> StepFinal {
        if !self.active_state && self.greatest == usize::MAX {
            return StepFinal::Store;
        }
        if demonstration == 0 {
            // The run that exceeds the maximum stops being counted: what is left over is never
            // written.
            if !(self.there_was_signal && self.pending_items >= self.greatest) {
                self.pending_items = self.pending_items.saturating_add(1);
            }
            return StepFinal::Retain;
        }
        self.there_was_signal = true;
        if self.pending_items > 0 {
            StepFinal::ReleaseKey
        } else {
            StepFinal::Store
        }
    }

    /// The held zeros; the counter goes back to zero: the writer releases them.
    pub fn take_pending(&mut self) -> usize {
        let pending_items = self.pending_items;
        self.pending_items = 0;
        pending_items
    }

    /// The zeros written when the order closes. With final trimming active: the minimum pause if
    /// there was signal, otherwise nothing; the held zeros are discarded and the pause is written
    /// in full. Without final trimming (only the interior maximum): the held ones, already bounded
    /// by the maximum.
    #[must_use]
    pub const fn pause_final(&self) -> usize {
        if !self.active_state {
            self.pending_items
        } else if self.there_was_signal {
            self.pause
        } else {
            0
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::{StepFinal, TrimSilenceFinal};

    /// Passes `samples` through the trimming and returns what would be written, with the close
    /// included.
    fn written(mut clipping: TrimSilenceFinal, samples: &[i16]) -> Vec<i16> {
        let mut output_result = Vec::new();
        for &demonstration in samples {
            match clipping.receive(demonstration) {
                StepFinal::Retain => {}
                StepFinal::Store => output_result.push(demonstration),
                StepFinal::ReleaseKey => {
                    output_result.extend(std::iter::repeat_n(0, clipping.take_pending()));
                    output_result.push(demonstration);
                }
            }
        }
        output_result.extend(std::iter::repeat_n(0, clipping.pause_final()));
        output_result
    }

    #[test]
    fn internal_limit_shortens_clause_pause_but_preserves_word_pause() {
        let mut samples = vec![5];
        samples.extend([0; 3]); // pause between words: it stays
        samples.push(6);
        samples.extend([0; 50]); // pause of a clause: it is shortened
        samples.push(7);
        let clipping = TrimSilenceFinal::trimming(0).with_maximum_interior(Some(10));
        let mut anticipated = vec![5, 0, 0, 0, 6];
        anticipated.extend([0; 10]);
        anticipated.push(7);
        assert_eq!(written(clipping, &samples), anticipated);
        // Without a maximum, the interior pause comes out whole.
        let without_limit = TrimSilenceFinal::trimming(0);
        assert_eq!(written(without_limit, &samples).len(), samples.len());
    }

    #[test]
    fn internal_limit_counts_across_chunks_without_touching_the_start() {
        // Zeros before the first signal are not touched, even if they exceed the maximum.
        let mut clipping = TrimSilenceFinal::inactive().with_maximum_interior(Some(2));
        let mut output_result = Vec::new();
        for demonstration in [0, 0, 0, 0, 9, 0, 0, 0, 0, 0, 8] {
            match clipping.receive(demonstration) {
                StepFinal::Retain => {}
                StepFinal::Store => output_result.push(demonstration),
                StepFinal::ReleaseKey => {
                    output_result.extend(std::iter::repeat_n(0, clipping.take_pending()));
                    output_result.push(demonstration);
                }
            }
        }
        // the 4 zeros at the start stay, and the 5 inside are cut to 2
        assert_eq!(output_result, [0, 0, 0, 0, 9, 0, 0, 8]);
    }

    #[test]
    fn maximum_without_final_trim_also_limits_queue() {
        let clipping = TrimSilenceFinal::inactive().with_maximum_interior(Some(3));
        assert_eq!(written(clipping, &[4, 0, 0, 0, 0, 0, 0]), [4, 0, 0, 0]);
    }

    #[test]
    fn zero_or_unset_maximum_does_not_limit() {
        let samples = [1, 0, 0, 0, 0, 2];
        for greatest in [None, Some(0)] {
            let clipping = TrimSilenceFinal::inactive().with_maximum_interior(greatest);
            assert_eq!(written(clipping, &samples), samples);
        }
    }

    #[test]
    fn disabled_mode_writes_input_unchanged() {
        let mut clipping = TrimSilenceFinal::inactive();
        for demonstration in [0, 0, 5, 0] {
            assert_eq!(clipping.receive(demonstration), StepFinal::Store);
        }
        assert_eq!(clipping.pending_items(), 0);
        assert_eq!(clipping.pause_final(), 0);
        assert_eq!(
            TrimSilenceFinal::according_to(false, 120),
            TrimSilenceFinal::inactive()
        );
        assert_eq!(
            TrimSilenceFinal::according_to(true, 120),
            TrimSilenceFinal::trimming(120)
        );
    }

    #[test]
    fn trailing_zeros_are_retained_and_only_pause_is_released() {
        let mut clipping = TrimSilenceFinal::trimming(3);
        assert_eq!(clipping.receive(7), StepFinal::Store);
        for _ in 0..10 {
            assert_eq!(clipping.receive(0), StepFinal::Retain);
        }
        assert_eq!(clipping.pending_items(), 10);
        assert_eq!(clipping.pause_final(), 3);
    }

    #[test]
    fn pause_is_completed_when_synthesis_outputs_too_few_zeros() {
        let mut clipping = TrimSilenceFinal::trimming(120);
        assert_eq!(clipping.receive(4), StepFinal::Store);
        assert_eq!(clipping.receive(0), StepFinal::Retain);
        // The synthesis left a single zero: the minimum pause is completed with silence.
        assert_eq!(clipping.pause_final(), 120);
    }

    #[test]
    fn internal_pause_releases_fully_when_signal_arrives() {
        let mut clipping = TrimSilenceFinal::trimming(3);
        assert_eq!(clipping.receive(7), StepFinal::Store);
        for _ in 0..8 {
            assert_eq!(clipping.receive(0), StepFinal::Retain);
        }
        assert_eq!(clipping.receive(9), StepFinal::ReleaseKey);
        assert_eq!(clipping.take_pending(), 8);
        assert_eq!(clipping.pending_items(), 0);
        // Signal with the counter at zero releases nothing.
        assert_eq!(clipping.receive(0), StepFinal::Retain);
        assert_eq!(clipping.take_pending(), 1);
        assert_eq!(clipping.receive(-1), StepFinal::Store);
    }

    #[test]
    fn empty_synthesis_leaves_no_queue() {
        let clipping = TrimSilenceFinal::trimming(120);
        assert_eq!(clipping.pending_items(), 0);
        assert_eq!(clipping.pause_final(), 0);
    }

    #[test]
    fn all_zero_synthesis_adds_no_pause() {
        let mut clipping = TrimSilenceFinal::trimming(2);
        for _ in 0..5 {
            assert_eq!(clipping.receive(0), StepFinal::Retain);
        }
        // Without any sample with signal there is nothing to separate: no silence is added.
        assert_eq!(clipping.pause_final(), 0);
    }

    #[test]
    fn samples_of_one_and_minus_one_are_not_silence() {
        let mut clipping = TrimSilenceFinal::trimming(1);
        assert_eq!(clipping.receive(0), StepFinal::Retain);
        assert_eq!(clipping.receive(1), StepFinal::ReleaseKey);
        assert_eq!(clipping.take_pending(), 1);
        assert_eq!(clipping.receive(0), StepFinal::Retain);
        assert_eq!(clipping.receive(-1), StepFinal::ReleaseKey);
    }
}
