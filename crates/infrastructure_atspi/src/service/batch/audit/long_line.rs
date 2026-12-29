//! Reads by parts a line of a document that does not fit in one fragment.
//!
//! A log or a data file without line breaks can be one line of thousands of characters. Each part
//! ends in a whole word and is a line of its own, so nothing of it is lost.

use std::fmt::Write as _;
use std::time::Instant;

use domain::{RangeText, ReferenceObject, TextFixed, whole_words};

use super::super::selection_text::walk::width;
use super::protocol::Container;
use super::{FragmentReview, MAXIMUM_DOCUMENT_FRAGMENTS, RequestReview, Step, TIMEOUT};
use crate::review_content::BYTES_FRAGMENT;
use crate::service::ServiceMirror;
use application_layer::queries::{AskedText, QueryRefusal, Reply, TextQueries};

/// A part is a line to go through with the arrows, and its numbers in words have to fit in a phrase.
const PART_BYTES: usize = 400;

impl RequestReview {
    // Keep what came of the rest of a line, and go on after it.
    pub(super) fn save_part(
        &mut self,
        view: Container,
        rest: RangeText,
        (text, is_wide): (&str, bool),
    ) {
        let places = |text: &str| text.chars().map(|it| width(it, is_wide)).sum::<usize>();
        let text = &text[..text.floor_char_boundary(PART_BYTES)];
        let is_whole = places(text) >= rest.sequence_length();
        let kept = if is_whole { text } else { whole_words(text) };
        let end = rest.startup_state() + places(kept);
        let (Ok(range_extent), Ok(remaining)) = (
            RangeText::new(rest.startup_state(), end, rest.end_point()),
            RangeText::new(end, rest.end_point(), rest.end_point()),
        ) else {
            self.incomplete();
            return;
        };
        // The break at the end of the line is not a line of its own.
        if !kept.trim().is_empty() {
            let mut spoken_text = TextFixed::new();
            let _ = spoken_text.write_str(kept);
            self.fragments.push(FragmentReview {
                range_extent,
                spoken_text,
                strip_off: None,
                is_wide,
            });
        }
        if range_extent.is_empty_value() {
            self.incomplete();
        } else if remaining.is_empty_value() {
            self.advance_after_line(view, rest.end_point(), None, true);
        } else if self.fragments.len() >= MAXIMUM_DOCUMENT_FRAGMENTS {
            self.incomplete();
        } else {
            self.step = Step::Part(view, remaining);
        }
    }
}

impl ServiceMirror {
    // Ask for the next part, which is never longer than what fits.
    pub(super) fn advance_part_review(
        &mut self,
        request: &mut RequestReview,
        view: Container,
        rest: RangeText,
    ) -> Result<(), QueryRefusal> {
        if !request.text_line.active_state() {
            let end = rest.end_point().min(rest.startup_state() + PART_BYTES);
            let source = ReferenceObject {
                sender: &request.accessible_object.sender,
                file_path: &request.accessible_object.file_path,
            };
            let place = |offset: usize| i32::try_from(offset).unwrap_or(i32::MAX);
            let range = place(rest.startup_state())..place(end);
            self.start_text_range(&mut request.text_line, source, range)?;
        }
        let mut text = TextFixed::<BYTES_FRAGMENT>::new();
        match self.advance_text(&mut request.text_line, &mut text)? {
            Reply::Pending => {}
            Reply::Ready(()) => {
                let is_wide = request.text_line.is_wide();
                request.save_part(view, rest, (text.as_str(), is_wide));
                // a long line has as long as it needs while its parts go on coming
                request.upper_bound = Instant::now() + TIMEOUT;
            }
            Reply::Unavailable => request.incomplete(),
        }
        Ok(())
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use application_layer::queries::StateReview;

    const VIEW: Container = Container {
        x: 0,
        y: 0,
        width: 1,
        high: 1,
    };

    fn request(length: i32) -> RequestReview {
        let mut request = RequestReview::new_document_lines(ReferenceObject {
            sender: ":1.1",
            file_path: "/text",
        });
        request.sequence_length = length;
        request
    }

    fn range(start: usize, end: usize) -> RangeText {
        RangeText::new(start, end, end).unwrap()
    }

    // Every word of a long line is in one part, and the reading goes on in the next line.
    #[test]
    fn a_long_line_is_read_whole_by_parts() {
        let line = "año ".repeat(700) + "fin\n";
        let length = line.chars().count();
        let mut request = request(i32::try_from(length + 5).unwrap());
        let mut rest = range(0, length);
        loop {
            let mut text = TextFixed::<BYTES_FRAGMENT>::new();
            let asked: String = line
                .chars()
                .skip(rest.startup_state())
                .take(BYTES_FRAGMENT)
                .collect();
            text.write_str(&asked).unwrap();
            request.save_part(VIEW, rest, (text.as_str(), false));
            match request.step {
                Step::Part(_, next) => rest = next,
                _ => break,
            }
        }
        assert!(request.step == Step::Line(VIEW, i32::try_from(length).unwrap()));
        assert_eq!(request.fragments.len(), 9);
        let words = |text: &str| {
            text.split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let read: Vec<_> = request
            .fragments
            .iter()
            .flat_map(|part| words(part.spoken_text.as_str()))
            .collect();
        assert_eq!(read, words(&line));
        for part in &request.fragments {
            let place = line.chars().skip(part.range_extent.startup_state());
            let expected: String = place.take(part.range_extent.sequence_length()).collect();
            assert_eq!(part.spoken_text.as_str(), expected);
        }
    }

    // An emoji takes two places in some applications and one in others, and no letter is repeated.
    #[test]
    fn a_line_with_an_emoji_goes_on_after_what_was_kept() {
        for (is_wide, emoji) in [(true, 2), (false, 1)] {
            let mut request = request(1_000);
            // the application gives as many places as were asked
            let part = format!("🦀{}", "a".repeat(PART_BYTES - emoji));
            request.save_part(VIEW, range(0, 1_000), (&part, is_wide));
            // four bytes of the emoji and 396 letters fit
            let end = 396 + emoji;
            assert!(
                request.step == Step::Part(VIEW, range(end, 1_000)),
                "{is_wide}"
            );
        }
    }

    // The line that comes again for its break is known by its whole range, and not by its last part.
    #[test]
    fn a_divided_line_goes_on_after_its_break() {
        let mut request = request(1_204);
        let text = |length: usize| {
            let mut text = TextFixed::new();
            let _ = text.write_str(&"a".repeat(length));
            text
        };
        // it does not fit, so it is read by parts
        request.save_line(
            VIEW,
            Some(range(0, 1_200)),
            (&text(BYTES_FRAGMENT + 1), false),
        );
        while let Step::Part(_, rest) = request.step {
            request.save_part(
                VIEW,
                rest,
                (&"a".repeat(rest.sequence_length().min(PART_BYTES)), false),
            );
        }
        assert!(request.step == Step::Line(VIEW, 1_200));
        assert!(request.skips_line_break(VIEW, 1_200, Some(range(0, 1_200))));
        assert!(request.step == Step::Line(VIEW, 1_201));
        // the next line is not the same one
        assert!(!request.skips_line_break(VIEW, 1_201, Some(range(1_201, 1_204))));
    }

    // The last place is taken by the end of the text, so nothing is missing.
    #[test]
    fn a_full_review_is_whole_if_nothing_follows() {
        for (length, status) in [
            (4_096, StateReview::CompleteState),
            (4_097, StateReview::Partial),
        ] {
            let mut request = request(length);
            for start in 0..MAXIMUM_DOCUMENT_FRAGMENTS {
                let line = RangeText::new(start, start + 1, 5_000).unwrap();
                request.save_part(VIEW, line, ("a", false));
            }
            assert_eq!(request.fragments.len(), MAXIMUM_DOCUMENT_FRAGMENTS);
            assert_eq!(request.current_status, status);
        }
    }

    // A single word without end is cut where it no longer fits, and an empty answer ends the reading.
    #[test]
    fn a_line_without_spaces_is_cut_anywhere_and_never_repeats() {
        let mut request = request(3_000);
        request.save_part(VIEW, range(0, 3_000), (&"a".repeat(BYTES_FRAGMENT), false));
        assert!(request.step == Step::Part(VIEW, range(PART_BYTES, 3_000)));
        request.save_part(VIEW, range(PART_BYTES, 3_000), ("", false));
        assert_eq!(request.current_status, StateReview::Partial);
    }
}
