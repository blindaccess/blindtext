//! What counts as a sample of a tree measurement, and the failure of a run without any.

use std::error::Error;

/// What a focus batch did, as far as a measurement cares.
#[derive(Clone, Copy, Debug)]
pub(super) struct BatchFigures {
    pub replies: usize,
    pub requests: usize,
    pub complete: bool,
    pub expired: bool,
}

/// A batch is a sample if something answered, or if the mirror had all of it.
pub(super) const fn is_sample(figures: BatchFigures) -> bool {
    figures.replies > 0 || (figures.requests == 0 && figures.complete && !figures.expired)
}

/// Fails a run that measured nothing, saying why.
pub(super) fn require_samples(measured: usize, failure: &str) -> Result<(), Box<dyn Error>> {
    if measured == 0 {
        return Err(failure.into());
    }
    Ok(())
}

/// The batches that the events asked for, and how many of them were samples.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct BatchTally {
    pub asked: usize,
    pub measured: usize,
}

impl BatchTally {
    pub(super) const fn note(&mut self, is_sample: bool) {
        self.asked += 1;
        self.measured += is_sample as usize;
    }

    /// Fails if something was asked and nothing answered. Without events there was nothing to measure.
    pub(super) fn require(self, failure: &str) -> Result<(), Box<dyn Error>> {
        if self.asked == 0 {
            return Ok(());
        }
        require_samples(self.measured, failure)
    }
}

/// Resident memory and peak of a process in KiB, from its `status` of `/proc`. What cannot be read is not
/// zero.
pub(super) fn process_memory(status: &str) -> Result<(u64, u64), String> {
    let kib = |key: &str| {
        let mut lines = status.lines();
        let value = lines.find_map(|line| line.strip_prefix(key));
        let number = value.and_then(|value| value.split_whitespace().next());
        let number = number.and_then(|number| number.parse::<u64>().ok());
        number.ok_or_else(|| messages::diagnostics::unreadable_memory(key))
    };
    Ok((kib("VmRSS:")?, kib("VmHWM:")?))
}

#[cfg(test)]
mod test_suite {
    use super::{BatchFigures, BatchTally, is_sample, process_memory, require_samples};

    #[test]
    fn a_memory_that_cannot_be_read_is_an_error() {
        let whole = "Name:\tx\nVmHWM:\t  90 kB\nVmRSS:\t  70 kB\n";
        assert_eq!(process_memory(whole), Ok((70, 90)));
        for wrong in ["", "VmRSS:\t 70 kB\n", "VmRSS:\t x kB\nVmHWM:\t 90 kB\n"] {
            assert!(process_memory(wrong).is_err(), "{wrong}");
        }
    }

    // One answer is enough, and what was never asked is no failure.
    #[test]
    fn a_series_without_answers_fails() {
        for (answers, is_right) in [
            (&[][..], true),
            (&[false], false),
            (&[false, false], false),
            (&[false, true], true),
        ] {
            let mut tally = BatchTally::default();
            for answer in answers {
                tally.note(*answer);
            }
            assert_eq!(tally.require("nothing").is_ok(), is_right, "{answers:?}");
        }
    }

    #[test]
    fn only_an_answer_or_a_whole_cache_hit_is_a_sample() {
        let figures = |replies, requests, complete, expired| BatchFigures {
            replies,
            requests,
            complete,
            expired,
        };
        assert!(is_sample(figures(3, 4, false, true)));
        assert!(is_sample(figures(0, 0, true, false)));
        // skipped, expired without a reply, and finished with every request failed
        assert!(!is_sample(figures(0, 0, false, true)));
        assert!(!is_sample(figures(0, 4, false, true)));
        assert!(!is_sample(figures(0, 4, true, false)));
    }

    #[test]
    fn a_run_without_samples_fails() {
        assert!(require_samples(0, "nothing").is_err());
        assert!(require_samples(1, "nothing").is_ok());
    }
}
