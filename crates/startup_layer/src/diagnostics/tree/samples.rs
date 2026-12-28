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

#[cfg(test)]
mod test_suite {
    use super::{BatchFigures, is_sample, require_samples};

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
