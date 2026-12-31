//! What the silence that completes a callback means.

/// what the silence with which a callback completed its output was.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Padding {
    /// there was a current unfinished phrase: a gap was heard, and it is a defect.
    Subrun,
    /// there was nothing to say, the phrase had already ended, or the producer closed.
    ExpectedValue,
}

/// classifies a callback's silence fill. silence is an underrun only if the writer still had
/// samples to deliver from the current phrase; the natural end, the silence before synthesis, that
/// of a stream with nothing to say, and that of the producer's closing are expected.
pub(super) const fn classify_padding(
    there_was_silence: bool,
    phrase_pending: bool,
    disconnected: bool,
) -> Padding {
    if there_was_silence && phrase_pending && !disconnected {
        Padding::Subrun
    } else {
        Padding::ExpectedValue
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn silence_with_current_phrase_counts_as_subrun() {
        assert_eq!(classify_padding(true, true, false), Padding::Subrun);
    }

    #[test]
    fn silence_is_expected_for_finished_or_empty_phrases() {
        assert_eq!(classify_padding(true, false, false), Padding::ExpectedValue);
    }

    #[test]
    fn producer_shutdown_is_not_a_subrun() {
        assert_eq!(classify_padding(true, true, true), Padding::ExpectedValue);
    }

    #[test]
    fn callback_that_fills_output_has_no_padding() {
        assert_eq!(classify_padding(false, true, false), Padding::ExpectedValue);
    }
}
