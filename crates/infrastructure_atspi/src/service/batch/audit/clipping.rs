use std::fmt::Write as _;

use domain::{RangeText, TextFixed};

use super::super::selection_text::walk::width;
use super::protocol::{Container, range_segment_box, strip_off};
use super::{
    EndIndividual, FragmentReview, MAXIMUM_FRAGMENTS, RequestReview, ReviewScope, Step,
    StripReview, method_text,
};
use crate::batch::ArgumentsGeometry;
use crate::generated::constants::METHOD_ORG_A11Y_ATSPI_TEXT_GET_RANGE_EXTENTS;
use crate::service::ServiceMirror;
use application_layer::queries::{QueryRefusal, StateReview};

pub(super) struct LineClipping {
    text_line: FragmentReview,
    pending_check: Vec<RangeText>,
    visible_items: Vec<RangeText>,
}

impl LineClipping {
    fn new(text_line: FragmentReview) -> Option<Self> {
        let spoken_text = text_line.spoken_text.as_str();
        let places: usize = spoken_text
            .chars()
            .map(|character| width(character, text_line.is_wide))
            .sum();
        if text_line.spoken_text.trimmed() || places != text_line.range_extent.sequence_length() {
            return None;
        }
        let end_point =
            text_line.range_extent.end_point() - usize::from(spoken_text.ends_with('\n'));
        let range_extent = RangeText::new(
            text_line.range_extent.startup_state(),
            end_point,
            text_line.range_extent.end_point(),
        )
        .ok()?;
        Some(Self {
            text_line,
            pending_check: vec![range_extent],
            visible_items: Vec::new(),
        })
    }

    fn observe(&mut self, view: Container, range_segment: Container, range_extent: RangeText) {
        if !view.crosses_in_x(range_segment) {
            return;
        }
        match self.middle_of(range_extent) {
            Some(middle) if !view.contains_in_x(range_segment) => {
                self.add_to_end(middle, range_extent.end_point());
                self.add_to_end(range_extent.startup_state(), middle);
            }
            _ => self.preserve_state(range_extent),
        }
    }

    // Each character with the place where it begins.
    fn places(&self) -> impl Iterator<Item = (usize, char)> {
        let start = self.text_line.range_extent.startup_state();
        let characters = self.text_line.spoken_text.as_str().chars();
        characters.scan(start, |place, character| {
            let here = *place;
            *place += width(character, self.text_line.is_wide);
            Some((here, character))
        })
    }

    // Where the second half of a range begins, if it has more than one character.
    fn middle_of(&self, range_extent: RangeText) -> Option<usize> {
        let middle = range_extent.startup_state() + range_extent.sequence_length() / 2;
        let starts = self.places().map(|(place, _)| place).filter(|place| {
            (range_extent.startup_state() + 1..range_extent.end_point()).contains(place)
        });
        starts.min_by_key(|place| place.abs_diff(middle))
    }

    fn add_to_end(&mut self, startup_state: usize, end_point: usize) {
        if let Ok(range_extent) = RangeText::new(
            startup_state,
            end_point,
            self.text_line.range_extent.end_point(),
        ) {
            self.pending_check.push(range_extent);
        }
    }

    fn preserve_state(&mut self, range_extent: RangeText) {
        if let Some(previous) = self.visible_items.last_mut()
            && previous.end_point() == range_extent.startup_state()
            && let Ok(joined) = RangeText::new(
                previous.startup_state(),
                range_extent.end_point(),
                self.text_line.range_extent.end_point(),
            )
        {
            *previous = joined;
        } else {
            self.visible_items.push(range_extent);
        }
    }

    fn piece(&self, range_extent: RangeText) -> FragmentReview {
        let mut spoken_text = TextFixed::new();
        for (place, character) in self.places() {
            if (range_extent.startup_state()..range_extent.end_point()).contains(&place) {
                let _ = spoken_text.write_char(character);
            }
        }
        FragmentReview {
            range_extent,
            spoken_text,
            strip_off: self.text_line.strip_off,
            is_wide: self.text_line.is_wide,
        }
    }
}

impl RequestReview {
    // Uses the web line height and applies the clipping only in the flat review.
    pub(super) fn prepare_strip(&mut self, view: Container, mut piece: FragmentReview) {
        let is_clipped = self.chromium && self.scope == ReviewScope::Window;
        let is_blank = is_clipped && piece.spoken_text.as_str() == "\n";
        if is_blank {
            piece.spoken_text.clear();
        }
        // Without the box of the object there is nothing to compare the line with.
        if self.without_geometry
            || is_blank
            || (piece.range_extent.is_empty_value() && piece.spoken_text.is_empty())
        {
            self.next_line(view, piece);
        } else if is_clipped {
            if let Some(clipping) = LineClipping::new(piece) {
                self.clipping = Some(clipping);
                self.next_range_segment(view);
            } else {
                self.incomplete();
            }
        } else {
            self.pending = Some(piece);
            self.step = Step::Strip(view);
        }
    }

    fn next_range_segment(&mut self, view: Container) {
        let Some(clipping) = self.clipping.as_mut() else {
            self.incomplete();
            return;
        };
        if let Some(range_extent) = clipping.pending_check.pop() {
            self.step = Step::Clipping(view, range_extent);
        } else if let Some(clipping) = self.clipping.take() {
            self.store_clipping(view, &clipping);
        }
    }

    fn store_clipping(&mut self, view: Container, clipping: &LineClipping) {
        let available_items = MAXIMUM_FRAGMENTS.saturating_sub(self.fragments.len());
        let complete_values = clipping.visible_items.len() <= available_items;
        self.fragments.extend(
            clipping
                .visible_items
                .iter()
                .take(available_items)
                .map(|range_extent| clipping.piece(*range_extent)),
        );
        self.advance_after_line(
            view,
            clipping.text_line.range_extent.end_point(),
            clipping.text_line.strip_off,
            complete_values,
        );
    }

    fn observe_clipping(
        &mut self,
        view: Container,
        range_segment: Container,
        range_extent: RangeText,
    ) {
        let Some(clipping) = self.clipping.as_mut() else {
            self.incomplete();
            return;
        };
        if clipping.text_line.strip_off.is_none() {
            if range_segment.y >= view.background() {
                self.complete(StateReview::CompleteState);
                return;
            }
            let strip_off = StripReview {
                y: range_segment.y,
                high: range_segment.high,
            };
            if !view.crosses(strip_off) {
                self.incomplete();
                return;
            }
            self.start_uncertain |= self.fragments.is_empty()
                && clipping.text_line.range_extent.startup_state() > 0
                && strip_off.y > view.y;
            clipping.text_line.strip_off = Some(strip_off);
        }
        clipping.observe(view, range_segment, range_extent);
        self.next_range_segment(view);
    }
}

impl ServiceMirror {
    pub(super) fn advance_strip_review(
        &mut self,
        request: &mut RequestReview,
        view: Container,
    ) -> Result<(), QueryRefusal> {
        let method = request
            .pending
            .as_ref()
            .and_then(|piece| range_segment_method(piece.range_extent));
        let Some(method) = method else {
            request.incomplete();
            return Ok(());
        };
        let reply = self.query_review(request, method, strip_off)?;
        if request.scope == ReviewScope::Document {
            request.store_document_strip(view, &reply);
            return Ok(());
        }
        match reply {
            EndIndividual::InProgress => {}
            EndIndividual::Response(Some(strip_off)) if view.crosses(strip_off) => {
                request.save_strip(view, strip_off);
            }
            EndIndividual::Response(Some(strip_off)) if strip_off.y >= view.background() => {
                request.complete(StateReview::CompleteState);
            }
            _ => request.incomplete(),
        }
        Ok(())
    }

    pub(super) fn advance_audit_clipping(
        &mut self,
        request: &mut RequestReview,
        view: Container,
        range_extent: RangeText,
    ) -> Result<(), QueryRefusal> {
        let Some(method) = range_segment_method(range_extent) else {
            request.incomplete();
            return Ok(());
        };
        match self.query_review(request, method, range_segment_box)? {
            EndIndividual::InProgress => {}
            EndIndividual::Response(Some(range_segment)) => {
                request.observe_clipping(view, range_segment, range_extent);
            }
            _ => request.incomplete(),
        }
        Ok(())
    }
}

fn range_segment_method(range_extent: RangeText) -> Option<super::MethodIndividual<'static>> {
    let startup_state = i32::try_from(range_extent.startup_state()).ok()?;
    let end_point = i32::try_from(range_extent.end_point()).ok()?;
    Some(method_text(
        METHOD_ORG_A11Y_ATSPI_TEXT_GET_RANGE_EXTENTS,
        ArgumentsGeometry::Segment {
            startup_state,
            end_point,
        },
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::super::protocol::box_validated;
    use super::*;

    // The only visible letter comes after an emoji, which takes one place or two.
    #[test]
    fn a_line_with_an_emoji_is_clipped_between_its_letters() {
        for (is_wide, length) in [(true, 4), (false, 3)] {
            let mut spoken_text = TextFixed::new();
            spoken_text.write_str("a🦀b").unwrap();
            let mut clipping = LineClipping::new(FragmentReview {
                range_extent: RangeText::new(0, length, length).unwrap(),
                spoken_text,
                strip_off: None,
                is_wide,
            })
            .unwrap();
            let whole = clipping.pending_check[0];
            assert_eq!(clipping.piece(whole).spoken_text.as_str(), "a🦀b");
            let last = length - 1;
            let view = box_validated(20, 0, 10, 10).unwrap();
            while let Some(range) = clipping.pending_check.pop() {
                // the last letter is the only one inside
                let left = if range.startup_state() == last { 20 } else { 0 };
                let right = if range.end_point() == length { 30 } else { 20 };
                let place = box_validated(left, 0, right - left, 10).unwrap();
                clipping.observe(view, place, range);
            }
            let seen = clipping.visible_items.clone();
            assert_eq!(seen.len(), 1);
            assert_eq!(seen[0].startup_state(), last);
            assert_eq!(clipping.piece(seen[0]).spoken_text.as_str(), "b");
        }
    }
}
