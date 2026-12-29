use std::fmt::Write;

use domain::{RangeText, TextFixed};
use infrastructure_dbus::{Amount, List, MessageText};

use super::super::selection_text::walk::counts_in_utf16;
use super::{FragmentReview, MAXIMUM_FRAGMENTS, StripReview};
use crate::generated::responses::{
    read_response_org_a11y_atspi_text_get_offset_at_point,
    read_response_org_a11y_atspi_text_get_range_extents,
};
use application_layer::queries::StateReview;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Container {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub high: i32,
}

impl Container {
    pub(super) fn background(self) -> i32 {
        self.y + self.high
    }

    pub(super) fn crosses(self, strip_off: StripReview) -> bool {
        strip_off.y < self.background() && strip_off.background() > self.y
    }

    pub(super) fn right(self) -> i32 {
        self.x + self.width
    }

    pub(super) fn crosses_in_x(self, range_segment: Self) -> bool {
        self.x < range_segment.right() && range_segment.x < self.right()
    }

    pub(super) fn contains_in_x(self, range_segment: Self) -> bool {
        self.x <= range_segment.x && range_segment.right() <= self.right()
    }

    pub(super) fn point(self, attempt: usize) -> Option<(i32, i32)> {
        let abscissas = [4, 24, 0, self.width / 4, self.width / 2, self.width - 1];
        let ordered = [0, 3, 8, 16, 24];
        let delta_y = *ordered.get(attempt / abscissas.len())?;
        let delta_x = *abscissas.get(attempt % abscissas.len())?;
        Some((
            self.x + delta_x.min(self.width - 1),
            self.y + delta_y.min(self.high - 1),
        ))
    }
}

impl StripReview {
    pub(super) fn background(self) -> i32 {
        self.y + self.high
    }
}

// Accepts boxes with positive area whose edges fit in i32.
pub(super) fn box_validated(x: i32, y: i32, width: i32, high: i32) -> Option<Container> {
    if width <= 0 || high <= 0 {
        return None;
    }
    x.checked_add(width)?;
    y.checked_add(high)?;
    Some(Container { x, y, width, high })
}

pub(super) fn strip_off(correspondence: &MessageText<'_>) -> Option<StripReview> {
    let (_, y, _, high) = extension(correspondence)?;
    y.checked_add(high)?;
    (high > 0).then_some(StripReview { y, high })
}

pub(super) fn range_segment_box(correspondence: &MessageText<'_>) -> Option<Container> {
    let (x, y, width, high) = extension(correspondence)?;
    box_validated(x, y, width, high)
}

fn extension(correspondence: &MessageText<'_>) -> Option<(i32, i32, i32, i32)> {
    if correspondence
        .masthead()
        .data_fields
        .signature_body()
        .bytes()
        != b"iiii"
    {
        return None;
    }
    let mut message_body = correspondence.message_body();
    let extension = read_response_org_a11y_atspi_text_get_range_extents(&mut message_body).ok()?;
    (message_body.remaining() == 0).then_some(extension)
}

pub(super) fn displacement(correspondence: &MessageText<'_>) -> Option<i32> {
    if correspondence
        .masthead()
        .data_fields
        .signature_body()
        .bytes()
        != b"i"
    {
        return None;
    }
    let mut message_body = correspondence.message_body();
    let (item_position,) =
        read_response_org_a11y_atspi_text_get_offset_at_point(&mut message_body).ok()?;
    (item_position >= 0 && message_body.remaining() == 0).then_some(item_position)
}

pub(super) fn sequence_length(correspondence: &MessageText<'_>) -> Option<i32> {
    if correspondence
        .masthead()
        .data_fields
        .signature_body()
        .bytes()
        != b"v"
    {
        return None;
    }
    let mut input_values = correspondence.input_values();
    let Amount::Alternative(input_value) = input_values.next()?.ok()? else {
        return None;
    };
    let quantity = integer(&input_value.input_value().ok()?)?;
    (quantity >= 0 && input_values.next().is_none()).then_some(quantity)
}

pub(super) fn bounded(
    correspondence: &MessageText<'_>,
) -> Option<(Vec<FragmentReview>, StateReview)> {
    let listing = list_bounded(correspondence)?;
    assemble_bounded(listing)
}

fn list_bounded<'a>(correspondence: &MessageText<'a>) -> Option<List<'a>> {
    if correspondence
        .masthead()
        .data_fields
        .signature_body()
        .bytes()
        != b"a(iisv)"
    {
        return None;
    }
    let mut input_values = correspondence.input_values();
    let Amount::List(listing) = input_values.next()?.ok()? else {
        return None;
    };
    input_values.next().is_none().then_some(listing)
}

fn assemble_bounded(listing: List<'_>) -> Option<(Vec<FragmentReview>, StateReview)> {
    let mut fragments: Vec<FragmentReview> = Vec::new();
    for item in listing {
        if fragments.len() == MAXIMUM_FRAGMENTS {
            return Some((fragments, StateReview::Partial));
        }
        let fragment = read_bounded(item.ok()?)?;
        if fragments.last().is_some_and(|prior_state| {
            fragment.range_extent.startup_state() < prior_state.range_extent.end_point()
        }) {
            return None;
        }
        let trimmed = fragment.spoken_text.trimmed();
        fragments.push(fragment);
        if trimmed {
            return Some((fragments, StateReview::Partial));
        }
    }
    Some((fragments, StateReview::CompleteState))
}

fn read_bounded(input_value: Amount<'_>) -> Option<FragmentReview> {
    let Amount::Structure(mut data_fields) = input_value else {
        return None;
    };
    let (
        Some(Ok(Amount::I32(startup_state))),
        Some(Ok(Amount::I32(end_point))),
        Some(Ok(Amount::StringValue(string))),
    ) = (data_fields.next(), data_fields.next(), data_fields.next())
    else {
        return None;
    };
    let range_extent = range_extent(startup_state, end_point, end_point)?;
    let mut spoken_text = TextFixed::new();
    let text = string.spoken_text().ok()?;
    spoken_text.write_str(text).ok()?;
    Some(FragmentReview {
        range_extent,
        spoken_text,
        strip_off: None,
        is_wide: counts_in_utf16(text, range_extent.sequence_length()),
    })
}

fn integer(input_value: &Amount<'_>) -> Option<i32> {
    match input_value {
        Amount::I32(integer) => Some(*integer),
        _ => None,
    }
}

pub(super) fn range_extent(
    startup_state: i32,
    end_point: i32,
    sequence_length: i32,
) -> Option<RangeText> {
    RangeText::new(
        usize::try_from(startup_state).ok()?,
        usize::try_from(end_point).ok()?,
        usize::try_from(sequence_length).ok()?,
    )
    .ok()
}

pub(super) fn range_line(
    startup_state: i32,
    end_point: i32,
    from: i32,
    sequence_length: i32,
    previous: Option<RangeText>,
) -> Option<RangeText> {
    if from < startup_state || from > end_point {
        return None;
    }
    let range_extent = range_extent(startup_state, end_point, sequence_length)?;
    if previous.is_some_and(|prior_state| {
        range_extent.startup_state() < prior_state.end_point()
            || range_extent.startup_state() <= prior_state.startup_state()
    }) {
        return None;
    }
    Some(range_extent)
}
