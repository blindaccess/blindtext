//! Builds and validates raw audio format pods for mono or interleaved stereo output.

#![forbid(unsafe_code)]

mod analysis;

#[cfg(test)]
use analysis::matches_format;
pub(super) use analysis::{ResultFormat, analyze_format};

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
    pub fn new(frequency: u32) -> Self {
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

        let properties = [
            (SPA_FORMAT_MEDIA_TYPE, SPA_TYPE_ID, SPA_MEDIA_TYPE_AUDIO),
            (SPA_FORMAT_MEDIA_SUBTYPE, SPA_TYPE_ID, SPA_MEDIA_SUBTYPE_RAW),
            (
                SPA_FORMAT_AUDIO_FORMAT,
                SPA_TYPE_ID,
                SPA_AUDIO_FORMAT_F32_NATIVE,
            ),
            (SPA_FORMAT_AUDIO_RATE, SPA_TYPE_INT, frequency),
            (SPA_FORMAT_AUDIO_CHANNELS, SPA_TYPE_INT, u32::from(channels)),
        ];
        // Each property has six words: key, flags, size, type, value and padding.
        let (places, _) = words[4..].as_chunks_mut::<6>();
        for (place, (keycode, value_type, input_value)) in places.iter_mut().zip(properties) {
            *place = [keycode, 0, SIZE_VALUE, value_type, input_value, 0];
        }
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
        let bytes = bytes_pod(&FormatAudio::new(48_000));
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
        let mut bytes = bytes_pod(&FormatAudio::new(48_000));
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
        bytes.resize(super::analysis::line_up(bytes.len()).unwrap(), 0);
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
        let value_format = FormatAudio::new(48_000);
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
        let bytes = as_param_format(bytes_pod(&FormatAudio::new(44_100)));
        for sequence_length in 0..bytes.len() {
            assert!(!matches_format(&bytes[..sequence_length], 44_100));
        }
        let mut remaining_excess = bytes;
        remaining_excess.extend_from_slice(&[0, 0, 0, 0]);
        assert!(!matches_format(&remaining_excess, 44_100));
    }

    #[test]
    fn rejects_invalid_headers_types_values_and_sizes() {
        let original = as_param_format(bytes_pod(&FormatAudio::new(48_000)));
        for (offset, input_value) in [(4, 4), (8, 0), (12, 99), (24, 3), (28, 4), (32, 4)] {
            let mut bytes = original.clone();
            write_u32(&mut bytes, offset, input_value);
            assert!(!matches_format(&bytes, 48_000));
        }
        assert!(matches_format(
            &bytes_pod(&FormatAudio::new(48_000)),
            48_000
        ));
        let mut padding_no_zero = original;
        padding_no_zero[36] = 1;
        assert!(matches_format(&padding_no_zero, 48_000));
    }

    #[test]
    fn rejects_duplicate_required_fields_and_accepts_valid_unknown_property() {
        let original = as_param_format(bytes_pod(&FormatAudio::new(48_000)));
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
        let bytes = bytes_pod(&FormatAudio::new(48_000));
        let bytes = as_param_format(bytes);
        assert!(matches_format(&bytes, 48_000));
        assert!(!matches_format(&bytes, 44_100));
        assert!(!matches_format(&bytes, 0));
        assert!(!matches_format(&bytes, u32::MAX));
    }
    #[test]
    fn accepts_real_choice_none_and_rejects_unset_choice() {
        let base = FormatAudio::new(48_000);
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
            &bytes_pod(&FormatAudio::new(48_000)),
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
