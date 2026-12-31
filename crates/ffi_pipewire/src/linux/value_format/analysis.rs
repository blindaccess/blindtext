//! Checks the format that the server fixed, without trusting its sizes.

use super::{
    ALIGNMENT_POD, AMOUNT_FIELDS_REQUIRED, SIZE_MAXIMUM_POD, SIZE_OBJECT, SIZE_POD, SIZE_PROPERTY,
    SPA_AUDIO_CHANNEL_FL, SPA_AUDIO_CHANNEL_FR, SPA_AUDIO_CHANNEL_MONO,
    SPA_AUDIO_FORMAT_F32_NATIVE, SPA_FORMAT_AUDIO_CHANNELS, SPA_FORMAT_AUDIO_FORMAT,
    SPA_FORMAT_AUDIO_POSITION, SPA_FORMAT_AUDIO_RATE, SPA_FORMAT_MEDIA_SUBTYPE,
    SPA_FORMAT_MEDIA_TYPE, SPA_MEDIA_SUBTYPE_RAW, SPA_MEDIA_TYPE_AUDIO, SPA_PARAM_ENUM_FORMAT,
    SPA_PARAM_FORMAT, SPA_TYPE_ARRAY, SPA_TYPE_CHOICE, SPA_TYPE_ID, SPA_TYPE_INT, SPA_TYPE_OBJECT,
    SPA_TYPE_OBJECT_FORMAT,
};

/// Bit of the position of the channels, which only a stereo output needs.
const MASK_POSITION: u8 = 0x20;

/// Checks five fixed format fields; the object may keep `EnumFormat`.
///
/// Unknown fields are ignored if their header, bounds and alignment are valid.
#[cfg(test)]
#[must_use]
pub fn matches_format(bytes: &[u8], frequency: u32, channels: u8) -> bool {
    analyze_format(bytes, frequency, channels) == ResultFormat::Matches
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ResultFormat {
    Matches,
    Unlike,
    Invalid,
}

fn header_validates(bytes: &[u8], frequency: u32, channels: u8) -> bool {
    if !matches!(channels, 1 | 2) {
        return false;
    }
    if frequency == 0 || frequency > i32::MAX as u32 || bytes.len() > SIZE_MAXIMUM_POD {
        return false;
    }
    let Some(size_body) =
        read_u32(bytes, 0).and_then(|input_value| usize::try_from(input_value).ok())
    else {
        return false;
    };
    let Some(size_total) = SIZE_POD.checked_add(size_body) else {
        return false;
    };
    if size_total != bytes.len() || size_total < SIZE_POD + SIZE_OBJECT {
        return false;
    }
    if read_u32(bytes, 4) != Some(SPA_TYPE_OBJECT)
        || read_u32(bytes, 8) != Some(SPA_TYPE_OBJECT_FORMAT)
        || !matches!(
            read_u32(bytes, 12),
            Some(SPA_PARAM_FORMAT | SPA_PARAM_ENUM_FORMAT)
        )
    {
        return false;
    }

    true
}

/// One property of the object, with its value still in the wire form.
struct Property<'a> {
    keycode: u32,
    value_type: u32,
    value: &'a [u8],
    end_point: usize,
}

// The complete property and its padding must fit in the POD before it is interpreted.
fn read_property(bytes: &[u8], cursor: usize) -> Option<Property<'_>> {
    if !cursor.is_multiple_of(ALIGNMENT_POD) {
        return None;
    }
    let [keycode, _, extent, value_type] = read_words(bytes, cursor)?;
    let start = cursor.checked_add(SIZE_PROPERTY)?;
    let end_value = start.checked_add(usize::try_from(extent).ok()?)?;
    let end_point = line_up(end_value)?;
    bytes.get(start..end_point)?;
    Some(Property {
        keycode,
        value_type,
        value: bytes.get(start..end_value)?,
        end_point,
    })
}

pub(crate) fn analyze_format(bytes: &[u8], frequency: u32, channels: u8) -> ResultFormat {
    if !header_validates(bytes, frequency, channels) {
        return ResultFormat::Invalid;
    }
    let mut cursor = SIZE_POD + SIZE_OBJECT;
    let mut seen = 0_u8;
    let mut different = false;
    while cursor < bytes.len() {
        let Some(property) = read_property(bytes, cursor) else {
            return ResultFormat::Invalid;
        };
        let Some((mask, matches)) = evaluate(&property, frequency, channels) else {
            return ResultFormat::Invalid;
        };
        if seen & mask != 0 {
            return ResultFormat::Invalid;
        }
        seen |= mask;
        different |= !matches;
        cursor = property.end_point;
    }
    let fixed_fields = (1_u8 << AMOUNT_FIELDS_REQUIRED) - 1;
    let required = if channels == 2 {
        fixed_fields | MASK_POSITION
    } else {
        fixed_fields
    };
    if different || seen & required != required {
        ResultFormat::Unlike
    } else {
        ResultFormat::Matches
    }
}

/// Bit of the property and whether its value is the one expected; an unknown one has no bit. `None`
/// if it is malformed.
fn evaluate(property: &Property<'_>, frequency: u32, channels: u8) -> Option<(u8, bool)> {
    let (item_index, value_type, value) = match property.keycode {
        SPA_FORMAT_MEDIA_TYPE => (0, SPA_TYPE_ID, SPA_MEDIA_TYPE_AUDIO),
        SPA_FORMAT_MEDIA_SUBTYPE => (1, SPA_TYPE_ID, SPA_MEDIA_SUBTYPE_RAW),
        SPA_FORMAT_AUDIO_FORMAT => (2, SPA_TYPE_ID, SPA_AUDIO_FORMAT_F32_NATIVE),
        SPA_FORMAT_AUDIO_RATE => (3, SPA_TYPE_INT, frequency),
        SPA_FORMAT_AUDIO_CHANNELS => (4, SPA_TYPE_INT, u32::from(channels)),
        SPA_FORMAT_AUDIO_POSITION => {
            return Some((MASK_POSITION, matches_position(property, channels)?));
        }
        _ => return Some((0, true)),
    };
    Some((1 << item_index, matches_value(property, value_type, value)?))
}

/// Whether the property fixes this value. A well-formed choice does not fix any.
fn matches_value(property: &Property<'_>, value_type: u32, expected: u32) -> Option<bool> {
    let Some((type_fixed, body)) = body_fixed(property).filter(|(_, body)| body.len() == 4) else {
        return choice_validates(property, value_type).then_some(false);
    };
    (type_fixed == value_type).then_some(read_u32(body, 0) == Some(expected))
}

/// Whether the channels are the ones of a mono or stereo output. A well-formed array of another
/// count or position is not broken.
fn matches_position(property: &Property<'_>, channels: u8) -> Option<bool> {
    let Some((type_fixed, body)) = body_fixed(property) else {
        return choice_validates(property, SPA_TYPE_ARRAY).then_some(false);
    };
    if type_fixed != SPA_TYPE_ARRAY || !positions_valid(body) {
        return None;
    }
    Some(if channels == 2 {
        body.len() == 16
            && read_words(body, 8) == Some([SPA_AUDIO_CHANNEL_FL, SPA_AUDIO_CHANNEL_FR])
    } else {
        body.len() == 12 && read_words(body, 8) == Some([SPA_AUDIO_CHANNEL_MONO])
    })
}

// The header and each Id must be complete, even if the position is optional.
fn positions_valid(message_body: &[u8]) -> bool {
    message_body.len() >= 8
        && read_words(message_body, 0) == Some([4, SPA_TYPE_ID])
        && (message_body.len() - 8).is_multiple_of(4)
}

/// The values among which a property lets choose; there is at least one, and all of one size.
struct Choice<'a> {
    class_kind: u32,
    child_type: u32,
    child_size: usize,
    values: &'a [u8],
}

impl<'a> Choice<'a> {
    fn read_from(property: &Property<'a>) -> Option<Self> {
        if property.value_type != SPA_TYPE_CHOICE {
            return None;
        }
        let [class_kind, _, child_size, child_type] = read_words(property.value, 0)?;
        let child_size = usize::try_from(child_size).ok().filter(|size| *size > 0)?;
        let values = property.value.get(16..)?;
        let is_whole = !values.is_empty() && values.len().is_multiple_of(child_size);
        is_whole.then_some(Self {
            class_kind,
            child_type,
            child_size,
            values,
        })
    }

    fn children(&self) -> std::slice::ChunksExact<'a, u8> {
        self.values.chunks_exact(self.child_size)
    }
}

// Verifies the Choice structure even when it does not represent a single fixed value.
fn choice_validates(property: &Property<'_>, child_expected: u32) -> bool {
    let Some(choice) = Choice::read_from(property) else {
        return false;
    };
    let minimum = match choice.class_kind {
        0 | 4 => 1,
        1 => 3,
        2 => 4,
        3 => 2,
        _ => return false,
    };
    choice.child_type == child_expected
        && choice.children().len() >= minimum
        && if child_expected == SPA_TYPE_ARRAY {
            choice.children().all(positions_valid)
        } else {
            choice.child_size == 4
        }
}

// Direct value or Choice(None) with identical values: no ranges or alternatives.
fn body_fixed<'a>(property: &Property<'a>) -> Option<(u32, &'a [u8])> {
    if property.value_type != SPA_TYPE_CHOICE {
        return Some((property.value_type, property.value));
    }
    let choice = Choice::read_from(property).filter(|choice| choice.class_kind == 0)?;
    let fixed = choice.children().next()?;
    choice
        .children()
        .all(|value| value == fixed)
        .then_some((choice.child_type, fixed))
}

fn read_words<const N: usize>(bytes: &[u8], start: usize) -> Option<[u32; N]> {
    let (words, _) = bytes.get(start..)?.as_chunks::<4>();
    let words = words.first_chunk::<N>()?;
    Some(words.map(u32::from_ne_bytes))
}

fn read_u32(bytes: &[u8], start: usize) -> Option<u32> {
    let end_point = start.checked_add(4)?;
    Some(u32::from_ne_bytes(
        bytes.get(start..end_point)?.try_into().ok()?,
    ))
}

pub(super) fn line_up(input_value: usize) -> Option<usize> {
    input_value
        .checked_add(ALIGNMENT_POD - 1)
        .map(|rounded| rounded & !(ALIGNMENT_POD - 1))
}
