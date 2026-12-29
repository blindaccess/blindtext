//! Firefox computes positions only from the first time that somebody asks for one. For about a
//! millisecond it answers that it knows none, and gives several blocks as only one line.

use std::time::{Duration, Instant};

use super::geometry::geometry_unknown;
use super::{EndIndividual, RequestReview, ReviewScope, Step, StripReview, protocol::Container};
use crate::mirror::Extents;

/// How long a review insists. An object may really have no position.
const PATIENCE: Duration = Duration::from_millis(50);
const MAXIMUM_QUESTIONS: u8 = 100;

/// What a review knows of the positions of its application. All its objects share it.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::service::batch) struct Awakening {
    is_gecko: bool,
    /// A line has come with its position, so the next ones are right.
    is_awake: bool,
    since: Option<Instant>,
    questions: u8,
}

impl Awakening {
    pub(super) fn note_toolkit(&mut self, toolkit: Option<&str>) {
        self.is_gecko = toolkit.is_some_and(|toolkit| toolkit.eq_ignore_ascii_case("gecko"));
    }

    // Tell whether to ask again for the position of an object.
    pub(super) fn awaits_position(&mut self, scope: ReviewScope, extents: Extents) -> bool {
        scope == ReviewScope::Document && geometry_unknown(extents) && self.insists(Instant::now())
    }

    // Tell whether a position that is not known is worth another question.
    fn insists(&mut self, now: Instant) -> bool {
        if !self.is_gecko || self.is_awake || self.questions == MAXIMUM_QUESTIONS {
            return false;
        }
        self.questions += 1;
        let since = *self.since.get_or_insert(now);
        now.saturating_duration_since(since) < PATIENCE
    }

    // Tell whether a line was asked before its application knew where the lines are.
    const fn doubts_line(&mut self) -> bool {
        let is_early = self.is_gecko && !self.is_awake;
        self.is_awake = true;
        is_early
    }
}

impl RequestReview {
    // Keep a web line, also when its application only knows its text. The first one that has a
    // position is read again.
    pub(super) fn store_document_strip(
        &mut self,
        view: Container,
        reply: &EndIndividual<Option<StripReview>>,
    ) {
        let geometry = match reply {
            EndIndividual::InProgress => return,
            EndIndividual::Response(geometry) => *geometry,
            EndIndividual::Unsuccessful => None,
        };
        let Some(mut piece) = self.pending.take() else {
            return;
        };
        let start = i32::try_from(piece.range_extent.startup_state());
        if geometry.is_some()
            && let Ok(start) = start
            && self.awakening.doubts_line()
        {
            self.step = Step::Line(view, start);
            return;
        }
        piece.strip_off = geometry;
        self.next_line(view, piece);
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use domain::{RangeText, TextFixed};

    use super::*;
    use crate::input_event::ReferenceObject;
    use crate::review_content::FragmentReview;

    const UNKNOWN: Extents = Extents {
        x: -1,
        y: -1,
        width: -1,
        height: -1,
    };
    const VIEW: Container = Container {
        x: 0,
        y: 0,
        width: 100,
        high: 60,
    };

    fn request(toolkit: &str) -> RequestReview {
        let mut request = RequestReview::new_document_lines(ReferenceObject {
            sender: ":1.7",
            file_path: "/list",
        });
        request.awakening.note_toolkit(Some(toolkit));
        request.sequence_length = 3;
        request
    }

    // Give a line with its position, as the application did.
    fn answer(request: &mut RequestReview, end: usize, text: &str) {
        let mut spoken_text = TextFixed::new_item();
        spoken_text.write_str(text).unwrap();
        request.pending = Some(FragmentReview {
            range_extent: RangeText::new_item(0, end, 3).unwrap(),
            spoken_text,
            strip_off: None,
            is_wide: false,
        });
        let strip = StripReview { y: 0, high: 20 };
        request.store_document_strip(VIEW, &EndIndividual::Response(Some(strip)));
    }

    // Only Firefox is insisted on, and an object without a position does not hold the review.
    #[test]
    fn an_unknown_position_is_asked_again_for_a_while() {
        assert!(
            !request("GTK")
                .awakening
                .awaits_position(ReviewScope::Document, UNKNOWN)
        );
        let mut request = request("Gecko");
        let known = Extents { x: 8, ..UNKNOWN };
        assert!(
            !request
                .awakening
                .awaits_position(ReviewScope::Document, known)
        );
        let asked = (0..200)
            .filter(|_| {
                request
                    .awakening
                    .awaits_position(ReviewScope::Document, UNKNOWN)
            })
            .count();
        assert!((1..=usize::from(MAXIMUM_QUESTIONS)).contains(&asked));
        assert!(
            !request
                .awakening
                .awaits_position(ReviewScope::Document, UNKNOWN)
        );
        let mut late = Awakening {
            is_gecko: true,
            ..Awakening::default()
        };
        let start = Instant::now();
        assert!(late.insists(start) && !late.insists(start + PATIENCE));
    }

    // The three blocks that came as one line are read again, and nothing is read twice after that.
    #[test]
    fn the_first_line_with_a_position_is_read_again() {
        let mut first = request("Gecko");
        answer(&mut first, 3, "\u{fffc}\u{fffc}\u{fffc}");
        assert!(first.fragments.is_empty() && first.step == Step::Line(VIEW, 0));
        for request in [&mut first, &mut request("Chromium")] {
            answer(request, 1, "\u{fffc}");
            assert_eq!(request.fragments.len(), 1);
            assert!(request.step == Step::Line(VIEW, 1));
        }
    }
}
