//! Pure rules for analyzing characters in text.

use std::iter::FusedIterator;

/// Returns the first run of the same Unicode character that reaches the threshold.
///
/// The threshold is the minimum number of consecutive identical characters and must be at least
/// two. The result contains the run with the character, the starting offset in bytes and the full
/// length; it does not build text nor decide how to pronounce the repetition.
#[must_use]
pub fn repetition_character(spoken_text: &str, threshold: usize) -> Option<SegmentRepeated> {
    segments_repeated(spoken_text, threshold).next()
}

/// Run of the same consecutive Unicode character that reaches the repetition threshold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SegmentRepeated {
    /// The character that repeats.
    pub character: char,
    /// Starting offset of the run in bytes within the text.
    pub startup_state: usize,
    /// Number of consecutive identical characters in the run.
    pub quantity: usize,
}

/// Iterator over the runs of the same consecutive Unicode character.
#[derive(Debug, Clone)]
struct SegmentsRepeated<'a> {
    indices: std::str::CharIndices<'a>,
    threshold: usize,
    pending: Option<(usize, char)>,
}

impl Iterator for SegmentsRepeated<'_> {
    type Item = SegmentRepeated;

    fn next(&mut self) -> Option<Self::Item> {
        let (mut startup_state, mut current_item) =
            self.pending.take().or_else(|| self.indices.next())?;
        let mut quantity = 1;

        for (item_index, character) in self.indices.by_ref() {
            if character == current_item {
                quantity += 1;
                continue;
            }
            if quantity >= self.threshold {
                self.pending = Some((item_index, character));
                return Some(SegmentRepeated {
                    character: current_item,
                    startup_state,
                    quantity,
                });
            }
            startup_state = item_index;
            current_item = character;
            quantity = 1;
        }

        (quantity >= self.threshold).then_some(SegmentRepeated {
            character: current_item,
            startup_state,
            quantity,
        })
    }
}

impl FusedIterator for SegmentsRepeated<'_> {}

/// Walks the text and returns, in order, all runs of the same consecutive Unicode character whose
/// length reaches the threshold.
///
/// The threshold is the minimum number of consecutive identical characters and must be at least
/// two. If it is less than two, the iterator returns nothing.
pub fn segments_repeated(
    spoken_text: &str,
    threshold: usize,
) -> impl FusedIterator<Item = SegmentRepeated> + '_ {
    let indices = if threshold < 2 {
        "".char_indices()
    } else {
        spoken_text.char_indices()
    };
    SegmentsRepeated {
        indices,
        threshold,
        pending: None,
    }
}

#[cfg(test)]
mod test_suite {
    use super::{SegmentRepeated, repetition_character, segments_repeated};

    #[test]
    fn detects_unicode_characters_and_counts_entire_span() {
        assert_eq!(
            repetition_character("ééé!", 3),
            Some(SegmentRepeated {
                character: 'é',
                startup_state: 0,
                quantity: 3,
            })
        );
        assert_eq!(
            repetition_character("🙂🙂x", 2),
            Some(SegmentRepeated {
                character: '🙂',
                startup_state: 0,
                quantity: 2,
            })
        );
    }

    #[test]
    fn honors_minimum_and_explicit_thresholds() {
        assert_eq!(repetition_character("áá", 3), None);
        assert_eq!(
            repetition_character("áá", 2),
            Some(SegmentRepeated {
                character: 'á',
                startup_state: 0,
                quantity: 2,
            })
        );
        assert_eq!(repetition_character("aa", 1), None);
        assert_eq!(repetition_character("aa", 0), None);
    }

    #[test]
    fn finds_first_segment_to_reach_threshold() {
        assert_eq!(
            repetition_character("aabbbcc", 3),
            Some(SegmentRepeated {
                character: 'b',
                startup_state: 2,
                quantity: 3,
            })
        );
        assert_eq!(repetition_character("abb", 3), None);
    }

    #[test]
    fn empty_text_returns_no_spans() {
        assert_eq!(repetition_character("", 2), None);
        assert_eq!(segments_repeated("", 2).collect::<Vec<_>>(), vec![]);
    }

    #[test]
    fn repeated_spans_respect_threshold() {
        assert_eq!(segments_repeated("aaa", 0).collect::<Vec<_>>(), vec![]);
        assert_eq!(segments_repeated("aaa", 1).collect::<Vec<_>>(), vec![]);
        assert_eq!(segments_repeated("a", 2).collect::<Vec<_>>(), vec![]);
        assert_eq!(
            segments_repeated("aa", 2).collect::<Vec<_>>(),
            vec![SegmentRepeated {
                character: 'a',
                startup_state: 0,
                quantity: 2,
            }]
        );
    }

    #[test]
    fn repeated_spans_multiple_spans_and_final_span() {
        let spoken_text = "aabbbcccc";
        let spans = segments_repeated(spoken_text, 2).collect::<Vec<_>>();
        assert_eq!(
            spans,
            vec![
                SegmentRepeated {
                    character: 'a',
                    startup_state: 0,
                    quantity: 2,
                },
                SegmentRepeated {
                    character: 'b',
                    startup_state: 2,
                    quantity: 3,
                },
                SegmentRepeated {
                    character: 'c',
                    startup_state: 5,
                    quantity: 4,
                },
            ]
        );
        assert_eq!(
            segments_repeated("aab", 2).collect::<Vec<_>>(),
            vec![SegmentRepeated {
                character: 'a',
                startup_state: 0,
                quantity: 2,
            }]
        );
    }

    #[test]
    fn repeated_segments_handle_multibyte_chars_and_byte_offsets() {
        // 'é' takes 2 bytes (0..2, 2..4), '🙂' takes 4 bytes (5..9, 9..13)
        let spoken_text = "éé!🙂🙂";
        let spans = segments_repeated(spoken_text, 2).collect::<Vec<_>>();
        assert_eq!(
            spans,
            vec![
                SegmentRepeated {
                    character: 'é',
                    startup_state: 0,
                    quantity: 2,
                },
                SegmentRepeated {
                    character: '🙂',
                    startup_state: 5, // 2+2 (éé) + 1 (!) = 5
                    quantity: 2,
                },
            ]
        );
    }

    #[test]
    fn first_item_matches_character_repetition() {
        let cases = [
            ("aabbbcc", 3),
            ("ééé!", 3),
            ("🙂🙂x", 2),
            ("abc", 2),
            ("", 2),
            ("aaa", 0),
            ("aaa", 1),
        ];

        for (spoken_text, threshold) in cases {
            let first_element = segments_repeated(spoken_text, threshold).next();
            let anticipated = repetition_character(spoken_text, threshold);
            assert_eq!(
                first_element, anticipated,
                "desacople en ({spoken_text:?}, {threshold})"
            );
        }
    }

    #[test]
    fn repeated_segments_keep_returning_none_after_exhaustion() {
        fn verify_fused<I: std::iter::FusedIterator>(_: &I) {}

        let mut iterator = segments_repeated("aabbb", 2);
        verify_fused(&iterator);

        assert_eq!(
            iterator.next(),
            Some(SegmentRepeated {
                character: 'a',
                startup_state: 0,
                quantity: 2,
            })
        );
        assert_eq!(
            iterator.next(),
            Some(SegmentRepeated {
                character: 'b',
                startup_state: 2,
                quantity: 3,
            })
        );
        assert_eq!(iterator.next(), None);
        assert_eq!(iterator.next(), None);
        assert_eq!(iterator.next(), None);

        let mut exhausted_per_threshold = segments_repeated("aaa", 1);
        assert_eq!(exhausted_per_threshold.next(), None);
        assert_eq!(exhausted_per_threshold.next(), None);
    }
}
