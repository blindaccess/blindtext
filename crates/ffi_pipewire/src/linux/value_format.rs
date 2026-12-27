//! Builds and validates raw audio format pods for mono or interleaved stereo output.

#![forbid(unsafe_code)]

const ALIGNMENT_POD: usize = 8;
const SIZE_POD: usize = 8;
const SIZE_PROPERTY: usize = 16;
const SIZE_VALUE: u32 = 4;
const SIZE_OBJECT: usize = 8;
const AMOUNT_FIELDS_REQUIRED: u8 = 5;
const SIZE_MAXIMUM_POD: usize = 4096;
const WORDS_MONO: usize = 34;
const WORDS_POD: usize = 42;
const SIZE_BODY: u32 = 128;

const SPA_TYPE_ID: u32 = 3;
const SPA_TYPE_INT: u32 = 4;
const SPA_TYPE_ARRAY: u32 = 13;
const SPA_TYPE_OBJECT: u32 = 15;
const SPA_TYPE_CHOICE: u32 = 19;
const SPA_TYPE_OBJECT_FORMAT: u32 = 0x0004_0003;
const SPA_PARAM_ENUM_FORMAT: u32 = 3;
const SPA_PARAM_FORMAT: u32 = 4;
const SPA_MEDIA_TYPE_AUDIO: u32 = 1;
const SPA_MEDIA_SUBTYPE_RAW: u32 = 1;
const SPA_FORMAT_AUDIO_FORMAT: u32 = 0x0001_0001;
const SPA_FORMAT_AUDIO_RATE: u32 = 0x0001_0003;
const SPA_FORMAT_AUDIO_CHANNELS: u32 = 0x0001_0004;
const SPA_FORMAT_AUDIO_POSITION: u32 = 0x0001_0005;
const SPA_AUDIO_CHANNEL_FL: u32 = 3;
const SPA_AUDIO_CHANNEL_FR: u32 = 4;
const SPA_AUDIO_CHANNEL_MONO: u32 = 2;
const SPA_AUDIO_FORMAT_F32_NATIVE: u32 = if cfg!(target_endian = "little") {
    0x11b
} else {
    0x11c
};

/// SPA output format with interleaved f32 samples in native endianness.
///
/// The frequency is written as `SPA_TYPE_Int`; the caller must pass a value between 1 and
/// `i32::MAX`, as that value type requires.
#[repr(C, align(8))]
pub struct FormatAudio {
    words: [u32; WORDS_POD],
    sequence_length: usize,
}

impl FormatAudio {
    /// Builds `SPA_PARAM_EnumFormat` for the given frequency.
    #[must_use]
    pub fn new_item(frequency: u32) -> Self {
        Self::with_channels(frequency, 1)
    }

    pub fn stereo(frequency: u32) -> Self {
        Self::with_channels(frequency, 2)
    }

    fn with_channels(frequency: u32, channels: u8) -> Self {
        let mut words = [0_u32; WORDS_POD];
        words[0] = SIZE_BODY;
        words[1] = SPA_TYPE_OBJECT;
        words[2] = SPA_TYPE_OBJECT_FORMAT;
        words[3] = SPA_PARAM_ENUM_FORMAT;

        write_property(
            &mut words,
            4,
            SPA_FORMAT_MEDIA_TYPE,
            SPA_TYPE_ID,
            SPA_MEDIA_TYPE_AUDIO,
        );
        write_property(
            &mut words,
            10,
            SPA_FORMAT_MEDIA_SUBTYPE,
            SPA_TYPE_ID,
            SPA_MEDIA_SUBTYPE_RAW,
        );
        write_property(
            &mut words,
            16,
            SPA_FORMAT_AUDIO_FORMAT,
            SPA_TYPE_ID,
            SPA_AUDIO_FORMAT_F32_NATIVE,
        );
        write_property(
            &mut words,
            22,
            SPA_FORMAT_AUDIO_RATE,
            SPA_TYPE_INT,
            frequency,
        );
        write_property(
            &mut words,
            28,
            SPA_FORMAT_AUDIO_CHANNELS,
            SPA_TYPE_INT,
            u32::from(channels),
        );
        let sequence_length = if channels == 2 {
            words[0] = SIZE_BODY + 32;
            // Position property: Array of two Ids, with element header.
            words[34..42].copy_from_slice(&[
                SPA_FORMAT_AUDIO_POSITION,
                0,
                16,
                SPA_TYPE_ARRAY,
                4,
                SPA_TYPE_ID,
                SPA_AUDIO_CHANNEL_FL,
                SPA_AUDIO_CHANNEL_FR,
            ]);
            WORDS_POD
        } else {
            WORDS_MONO
        };
        Self {
            words,
            sequence_length,
        }
    }

    /// Native words of the pod; the address is aligned to eight bytes.
    #[must_use]
    pub fn words(&self) -> &[u32] {
        &self.words[..self.sequence_length]
    }
}

const SPA_FORMAT_MEDIA_TYPE: u32 = 1;
const SPA_FORMAT_MEDIA_SUBTYPE: u32 = 2;

fn write_property(
    words: &mut [u32; WORDS_POD],
    start: usize,
    keycode: u32,
    value_type: u32,
    input_value: u32,
) {
    words[start] = keycode;
    words[start + 1] = 0;
    words[start + 2] = SIZE_VALUE;
    words[start + 3] = value_type;
    words[start + 4] = input_value;
    words[start + 5] = 0;
}

/// Checks five fixed format fields; the object may keep `EnumFormat`.
///
/// Unknown fields are ignored if their header, bounds and alignment are valid.
#[cfg(test)]
#[must_use]
pub fn matches_format(bytes: &[u8], frequency: u32, channels: u8) -> bool {
    analyze_format(bytes, frequency, channels) == ResultFormat::Matches
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ResultFormat {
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

struct PropertyFormat {
    keycode: u32,
    extent: usize,
    value_type: u32,
    start: usize,
    end_point: usize,
}

// The complete property and its padding must fit in the POD before it is interpreted.
fn read_property(bytes: &[u8], cursor: usize) -> Option<PropertyFormat> {
    if !cursor.is_multiple_of(ALIGNMENT_POD) {
        return None;
    }
    let keycode = read_u32(bytes, cursor)?;
    let extent = usize::try_from(read_u32(bytes, cursor.checked_add(8)?)?).ok()?;
    let value_type = read_u32(bytes, cursor.checked_add(12)?)?;
    let start = cursor.checked_add(SIZE_PROPERTY)?;
    let end_point = line_up(start.checked_add(extent)?)?;
    bytes.get(start..end_point)?;
    Some(PropertyFormat {
        keycode,
        extent,
        value_type,
        start,
        end_point,
    })
}

pub(super) fn analyze_format(bytes: &[u8], frequency: u32, channels: u8) -> ResultFormat {
    if !header_validates(bytes, frequency, channels) {
        return ResultFormat::Invalid;
    }
    let size_total = bytes.len();
    let mut cursor = SIZE_POD + SIZE_OBJECT;
    let mut located_state = 0_u8;
    let mut different = false;
    while cursor < size_total {
        let Some(PropertyFormat {
            keycode,
            extent: size_value,
            value_type: type_value,
            start,
            end_point: end_aligned,
        }) = read_property(bytes, cursor)
        else {
            return ResultFormat::Invalid;
        };
        let anticipated = match keycode {
            SPA_FORMAT_MEDIA_TYPE => Some((0, SPA_TYPE_ID, SPA_MEDIA_TYPE_AUDIO)),
            SPA_FORMAT_MEDIA_SUBTYPE => Some((1, SPA_TYPE_ID, SPA_MEDIA_SUBTYPE_RAW)),
            SPA_FORMAT_AUDIO_FORMAT => Some((2, SPA_TYPE_ID, SPA_AUDIO_FORMAT_F32_NATIVE)),
            SPA_FORMAT_AUDIO_RATE => Some((3, SPA_TYPE_INT, frequency)),
            SPA_FORMAT_AUDIO_CHANNELS => Some((4, SPA_TYPE_INT, u32::from(channels))),
            _ => None,
        };
        if keycode == SPA_FORMAT_AUDIO_POSITION {
            let Some((value_type, message_body)) = body_fixed(bytes, start, size_value, type_value)
            else {
                if located_state & 0x20 != 0
                    || !choice_validates(bytes, start, size_value, type_value, SPA_TYPE_ARRAY)
                {
                    return ResultFormat::Invalid;
                }
                different = true;
                located_state |= 0x20;
                cursor = end_aligned;
                continue;
            };
            if located_state & 0x20 != 0
                || value_type != SPA_TYPE_ARRAY
                || !positions_valid(message_body)
            {
                return ResultFormat::Invalid;
            }
            // A well-formed Array of another count or position is not broken.
            different |= if channels == 2 {
                message_body.len() != 16
                    || read_u32(message_body, 8) != Some(SPA_AUDIO_CHANNEL_FL)
                    || read_u32(message_body, 12) != Some(SPA_AUDIO_CHANNEL_FR)
            } else {
                message_body.len() != 12
                    || read_u32(message_body, 8) != Some(SPA_AUDIO_CHANNEL_MONO)
            };
            located_state |= 0x20;
        }
        if let Some((item_index, type_expected, value_expected)) = anticipated {
            let mask = 1_u8 << item_index;
            let Some((type_fixed, input_value)) = value_fixed(bytes, start, size_value, type_value)
            else {
                if located_state & mask != 0
                    || !choice_validates(bytes, start, size_value, type_value, type_expected)
                {
                    return ResultFormat::Invalid;
                }
                different = true;
                located_state |= mask;
                cursor = end_aligned;
                continue;
            };
            if located_state & mask != 0 || type_fixed != type_expected {
                return ResultFormat::Invalid;
            }
            different |= input_value != value_expected;
            located_state |= mask;
        }
        cursor = end_aligned;
    }
    let required_items = (1_u8 << AMOUNT_FIELDS_REQUIRED) - 1;
    let required_items = if channels == 2 {
        required_items | 0x20
    } else {
        required_items
    };
    if different || located_state & required_items != required_items {
        ResultFormat::Unlike
    } else {
        ResultFormat::Matches
    }
}

// The header and each Id must be complete, even if the position is optional.
fn positions_valid(message_body: &[u8]) -> bool {
    message_body.len() >= 8
        && read_u32(message_body, 0) == Some(4)
        && read_u32(message_body, 4) == Some(SPA_TYPE_ID)
        && (message_body.len() - 8).is_multiple_of(4)
}

// Verifies the Choice structure even when it does not represent a single fixed value.
fn choice_validates(
    bytes: &[u8],
    start: usize,
    extent: usize,
    value_type: u32,
    child_expected: u32,
) -> bool {
    if value_type != SPA_TYPE_CHOICE {
        return false;
    }
    let Some(message_body) = start
        .checked_add(extent)
        .and_then(|end_point| bytes.get(start..end_point))
    else {
        return false;
    };
    let (Some(class_kind), Some(child_size), Some(child_type)) = (
        read_u32(message_body, 0),
        read_u32(message_body, 8),
        read_u32(message_body, 12),
    ) else {
        return false;
    };
    let minimum = match class_kind {
        0 | 4 => 1,
        1 => 3,
        2 => 4,
        3 => 2,
        _ => return false,
    };
    let Some(input_values) = message_body.get(16..) else {
        return false;
    };
    let Ok(child_size) = usize::try_from(child_size) else {
        return false;
    };
    if child_type != child_expected
        || child_size == 0
        || (child_expected != SPA_TYPE_ARRAY && child_size != 4)
        || !input_values.len().is_multiple_of(child_size)
        || input_values.len() / child_size < minimum
    {
        return false;
    }
    if child_expected == SPA_TYPE_ARRAY {
        return input_values.chunks_exact(child_size).all(positions_valid);
    }
    true
}

// Direct value or Choice(None) with identical values: no ranges or alternatives.
fn body_fixed(bytes: &[u8], start: usize, extent: usize, value_type: u32) -> Option<(u32, &[u8])> {
    let message_body = bytes.get(start..start.checked_add(extent)?)?;
    if value_type != SPA_TYPE_CHOICE {
        return Some((value_type, message_body));
    }
    if read_u32(message_body, 0)? != 0 {
        return None;
    }
    let size_child = usize::try_from(read_u32(message_body, 8)?).ok()?;
    let type_child = read_u32(message_body, 12)?;
    let input_values = message_body.get(16..)?;
    if size_child == 0
        || input_values.len() < size_child
        || !input_values.len().is_multiple_of(size_child)
    {
        return None;
    }
    let fixed = input_values.get(..size_child)?;
    if input_values
        .chunks_exact(size_child)
        .any(|input_value| input_value != fixed)
    {
        return None;
    }
    Some((type_child, fixed))
}

fn value_fixed(bytes: &[u8], start: usize, extent: usize, value_type: u32) -> Option<(u32, u32)> {
    let (value_type, message_body) = body_fixed(bytes, start, extent, value_type)?;
    if message_body.len() != 4 {
        return None;
    }
    Some((value_type, read_u32(message_body, 0)?))
}

fn read_u32(bytes: &[u8], start: usize) -> Option<u32> {
    let end_point = start.checked_add(4)?;
    Some(u32::from_ne_bytes(
        bytes.get(start..end_point)?.try_into().ok()?,
    ))
}

fn line_up(input_value: usize) -> Option<usize> {
    input_value
        .checked_add(ALIGNMENT_POD - 1)
        .map(|rounded| rounded & !(ALIGNMENT_POD - 1))
}

#[cfg(test)]
mod test_suite {
    use super::{
        FormatAudio, SPA_TYPE_ARRAY, SPA_TYPE_CHOICE, SPA_TYPE_ID,
        matches_format as matches_channels,
    };

    fn matches_format(bytes: &[u8], frequency: u32) -> bool {
        matches_channels(bytes, frequency, 1)
    }

    #[test]
    fn distinguishes_valid_format_from_malformed_pod() {
        use super::{ResultFormat, analyze_format};
        let bytes = bytes_pod(&FormatAudio::new_item(48_000));
        assert_eq!(analyze_format(&bytes, 48_000, 1), ResultFormat::Matches);
        assert_eq!(analyze_format(&bytes, 44_100, 1), ResultFormat::Unlike);
        assert_eq!(
            analyze_format(&bytes[..bytes.len() - 1], 48_000, 1),
            ResultFormat::Invalid
        );
        let mut duplicate_record = bytes.clone();
        duplicate_record.extend_from_slice(&bytes[16..40]);
        write_u32(&mut duplicate_record, 0, 152);
        assert_eq!(
            analyze_format(&duplicate_record, 44_100, 1),
            ResultFormat::Invalid
        );
    }

    // POD captured from server 1.4.2: None repeats rate and channels.
    const CAPTURED_1_4_2: [u32; 62] = [
        0xf0,
        0xf,
        0x40003,
        3,
        1,
        0,
        0x14,
        0x13,
        0,
        0,
        4,
        3,
        1,
        0,
        2,
        0,
        0x14,
        0x13,
        0,
        0,
        4,
        3,
        1,
        0,
        0x10001,
        0,
        0x14,
        0x13,
        0,
        0,
        4,
        3,
        super::SPA_AUDIO_FORMAT_F32_NATIVE,
        0,
        0x10003,
        0,
        0x18,
        0x13,
        0,
        0,
        4,
        4,
        0xbb80,
        0xbb80,
        0x10004,
        0,
        0x18,
        0x13,
        0,
        0,
        4,
        4,
        1,
        1,
        0x10005,
        0,
        0xc,
        0xd,
        4,
        3,
        2,
        0,
    ];

    #[test]
    fn repeated_1_4_2_choice_none_is_fixed_when_all_match() {
        let bytes: Vec<u8> = CAPTURED_1_4_2
            .iter()
            .flat_map(|p| p.to_ne_bytes())
            .collect();
        assert!(matches_format(&bytes, 48_000));
        // The same captured mono POD remains valid when requesting stereo.
        assert_eq!(
            super::analyze_format(&bytes, 48_000, 2),
            super::ResultFormat::Unlike
        );
        for (item_index, input_value) in [(43, 44_100), (53, 2)] {
            let mut ambiguous = bytes.clone();
            write_u32(&mut ambiguous, item_index * 4, input_value);
            assert!(!matches_format(&ambiguous, 48_000));
        }
    }

    fn bytes_pod(value_format: &FormatAudio) -> Vec<u8> {
        value_format
            .words()
            .iter()
            .flat_map(|lexical_item| lexical_item.to_ne_bytes())
            .collect()
    }

    fn write_u32(bytes: &mut [u8], start: usize, input_value: u32) {
        bytes[start..start + 4].copy_from_slice(&input_value.to_ne_bytes());
    }

    fn format_with_positions(positions: &[u32], choice: bool) -> Vec<u8> {
        let mut bytes = bytes_pod(&FormatAudio::new_item(48_000));
        write_u32(&mut bytes, 128, u32::try_from(positions.len()).unwrap());
        let mut message_body = vec![4_u32, SPA_TYPE_ID];
        message_body.extend_from_slice(positions);
        let size_array = u32::try_from(message_body.len() * 4).unwrap();
        if choice {
            let mut choice = vec![0, 0, size_array, SPA_TYPE_ARRAY];
            choice.extend(message_body);
            message_body = choice;
        }
        let extent = u32::try_from(message_body.len() * 4).unwrap();
        bytes.extend(
            [
                super::SPA_FORMAT_AUDIO_POSITION,
                0,
                extent,
                if choice {
                    SPA_TYPE_CHOICE
                } else {
                    SPA_TYPE_ARRAY
                },
            ]
            .into_iter()
            .chain(message_body)
            .flat_map(u32::to_ne_bytes),
        );
        bytes.resize(super::line_up(bytes.len()).unwrap(), 0);
        let body_total = u32::try_from(bytes.len() - 8).unwrap();
        write_u32(&mut bytes, 0, body_total);
        bytes
    }

    #[test]
    fn other_channel_counts_have_distinct_valid_positions() {
        use super::{ResultFormat, analyze_format};
        for choice in [false, true] {
            let mono = format_with_positions(&[super::SPA_AUDIO_CHANNEL_MONO], choice);
            assert_eq!(analyze_format(&mono, 48_000, 1), ResultFormat::Matches);
            assert_eq!(analyze_format(&mono, 48_000, 2), ResultFormat::Unlike);
            for positions in [&[3, 4, 5][..], &[3, 4, 5, 6, 7, 8][..]] {
                let multichannel = format_with_positions(positions, choice);
                for channels in [1, 2] {
                    assert_eq!(
                        analyze_format(&multichannel, 48_000, channels),
                        ResultFormat::Unlike
                    );
                }
            }
        }
    }

    #[test]
    fn invalid_or_duplicate_positions_are_rejected_in_mono() {
        use super::{ResultFormat, analyze_format};
        for choice in [false, true] {
            let original = format_with_positions(&[super::SPA_AUDIO_CHANNEL_MONO], choice);
            let start_array = if choice { 168 } else { 152 };
            // Wrong Id size or Int type, even though all bytes exist.
            for (offset, input_value) in [(start_array, 8), (start_array + 4, 4)] {
                let mut damaged = original.clone();
                write_u32(&mut damaged, offset, input_value);
                for channels in [1, 2] {
                    assert_eq!(
                        analyze_format(&damaged, 48_000, channels),
                        ResultFormat::Invalid
                    );
                }
            }
            let mut duplicate_record = original.clone();
            duplicate_record.extend_from_slice(&original[136..]);
            let body_total = u32::try_from(duplicate_record.len() - 8).unwrap();
            write_u32(&mut duplicate_record, 0, body_total);
            for channels in [1, 2] {
                assert_eq!(
                    analyze_format(&duplicate_record, 48_000, channels),
                    ResultFormat::Invalid
                );
            }
        }
        // Thirteen Array bytes include only part of the second Id.
        let mut cut_short = format_with_positions(&[super::SPA_AUDIO_CHANNEL_MONO], false);
        write_u32(&mut cut_short, 144, 13);
        for channels in [1, 2] {
            assert_eq!(
                analyze_format(&cut_short, 48_000, channels),
                ResultFormat::Invalid
            );
        }
    }

    fn as_param_format(mut bytes: Vec<u8>) -> Vec<u8> {
        write_u32(&mut bytes, 12, 4);
        bytes
    }

    #[test]
    fn builds_aligned_pod_enum_format_and_recognizes_configured_format() {
        let value_format = FormatAudio::new_item(48_000);
        assert_eq!((value_format.words().as_ptr() as usize) % 8, 0);
        assert_eq!(value_format.words().len(), 34);
        let enum_format = bytes_pod(&value_format);
        assert_eq!(
            u32::from_ne_bytes(enum_format[12..16].try_into().unwrap()),
            3
        );
        let bytes = as_param_format(enum_format);
        assert!(matches_format(&bytes, 48_000));
    }

    #[test]
    fn rejects_every_truncation_and_trailing_bytes() {
        let bytes = as_param_format(bytes_pod(&FormatAudio::new_item(44_100)));
        for sequence_length in 0..bytes.len() {
            assert!(!matches_format(&bytes[..sequence_length], 44_100));
        }
        let mut remaining_excess = bytes;
        remaining_excess.extend_from_slice(&[0, 0, 0, 0]);
        assert!(!matches_format(&remaining_excess, 44_100));
    }

    #[test]
    fn rejects_invalid_headers_types_values_and_sizes() {
        let original = as_param_format(bytes_pod(&FormatAudio::new_item(48_000)));
        for (offset, input_value) in [(4, 4), (8, 0), (12, 99), (24, 3), (28, 4), (32, 4)] {
            let mut bytes = original.clone();
            write_u32(&mut bytes, offset, input_value);
            assert!(!matches_format(&bytes, 48_000));
        }
        assert!(matches_format(
            &bytes_pod(&FormatAudio::new_item(48_000)),
            48_000
        ));
        let mut padding_no_zero = original;
        padding_no_zero[36] = 1;
        assert!(matches_format(&padding_no_zero, 48_000));
    }

    #[test]
    fn rejects_duplicate_required_fields_and_accepts_valid_unknown_property() {
        let original = as_param_format(bytes_pod(&FormatAudio::new_item(48_000)));
        let mut duplicate_record = original.clone();
        let first_property = original[16..40].to_vec();
        duplicate_record.extend_from_slice(&first_property);
        write_u32(&mut duplicate_record, 0, 152);
        assert!(!matches_format(&duplicate_record, 48_000));

        let mut property_empties = original.clone();
        // Unknown key, flags, zero size and SPA_TYPE_None type without content.
        let words = [0x1234_u32, 0, 0, 1];
        property_empties.extend(words.iter().flat_map(|word| word.to_ne_bytes()));
        write_u32(&mut property_empties, 0, 144);
        assert!(matches_format(&property_empties, 48_000));

        let mut unrecognized = original;
        // Unknown key, flags, size, SPA_TYPE_Int, value and padding.
        let words = [0x1234_u32, 0, 4, 4, 7, 0];
        unrecognized.extend(words.iter().flat_map(|word| word.to_ne_bytes()));
        write_u32(&mut unrecognized, 0, 152);
        assert!(matches_format(&unrecognized, 48_000));
    }

    #[test]
    fn frequency_must_be_representable_and_match() {
        let bytes = bytes_pod(&FormatAudio::new_item(48_000));
        let bytes = as_param_format(bytes);
        assert!(matches_format(&bytes, 48_000));
        assert!(!matches_format(&bytes, 44_100));
        assert!(!matches_format(&bytes, 0));
        assert!(!matches_format(&bytes, u32::MAX));
    }
    #[test]
    fn accepts_real_choice_none_and_rejects_unset_choice() {
        let base = FormatAudio::new_item(48_000);
        let mut words = vec![208_u32, 15, 0x40003, 3];
        for property in base.words()[4..].as_chunks::<6>().0 {
            words.extend_from_slice(&[
                property[0],
                0,
                20,
                19,
                0,
                0,
                4,
                property[3],
                property[4],
                0,
            ]);
        }
        let mut bytes: Vec<u8> = words
            .iter()
            .flat_map(|lexical_item| lexical_item.to_ne_bytes())
            .collect();
        assert!(matches_format(&bytes, 48_000));
        write_u32(&mut bytes, 32, 1); // Choice(Range) todavía no fijado.
        assert!(!matches_format(&bytes, 48_000));
    }
    #[test]
    fn stereo_requires_exact_format_and_positions() {
        let value_format = FormatAudio::stereo(48_000);
        assert_eq!((value_format.words().as_ptr() as usize) % 8, 0);
        let original = bytes_pod(&value_format);
        assert_eq!(original.len(), 168);
        assert!(matches_channels(&original, 48_000, 2));
        assert!(!matches_channels(&original, 48_000, 1));
        assert!(!matches_channels(
            &bytes_pod(&FormatAudio::new_item(48_000)),
            48_000,
            2
        ));
        for (offset, input_value) in [
            (128, 1),
            (148, 4),
            (152, 8),
            (156, 4),
            (160, 4),
            (164, 3),
            (160, 0),
            (164, 0),
            (164, 3),
        ] {
            let mut bytes = original.clone();
            write_u32(&mut bytes, offset, input_value);
            assert!(!matches_channels(&bytes, 48_000, 2), "offset {offset}");
        }
        let mut duplicate_record = original.clone();
        duplicate_record.extend_from_slice(&original[136..168]);
        write_u32(&mut duplicate_record, 0, 192);
        assert!(!matches_channels(&duplicate_record, 48_000, 2));
        for sequence_length in 0..original.len() {
            assert!(!matches_channels(&original[..sequence_length], 48_000, 2));
        }
    }
    #[test]
    fn stereo_accepts_server_choice_none_positions_and_rejects_ambiguous_ones() {
        let mut bytes = bytes_pod(&FormatAudio::stereo(48_000));
        let positions = bytes.split_off(152);
        bytes.extend(
            [0_u32, 0, 16, SPA_TYPE_ARRAY]
                .into_iter()
                .flat_map(u32::to_ne_bytes),
        );
        bytes.extend(positions);
        write_u32(&mut bytes, 0, 176);
        write_u32(&mut bytes, 144, 32);
        write_u32(&mut bytes, 148, SPA_TYPE_CHOICE);
        assert!(matches_channels(&bytes, 48_000, 2));
        for (offset, input_value) in [(152, 1), (160, 12), (164, SPA_TYPE_ID), (176, 4), (180, 3)] {
            let mut incorrect = bytes.clone();
            write_u32(&mut incorrect, offset, input_value);
            assert!(!matches_channels(&incorrect, 48_000, 2));
        }
        for sequence_length in 0..bytes.len() {
            assert!(!matches_channels(&bytes[..sequence_length], 48_000, 2));
        }
    }
}
