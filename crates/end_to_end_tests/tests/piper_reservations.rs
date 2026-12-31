//! checks the Piper tensor with the destination owned by the caller.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

use ffi_linux::{AllocatorCounter, count_reservations};
use infrastructure_speech::piper::{
    ConfigurationPiper, ErrorConfigurationPiper, ErrorEncodingPiper, MAX_BYTES_JSON,
};
use std::hint::black_box;

#[global_allocator]
static ALLOCATOR: AllocatorCounter = AllocatorCounter;

const SPEECH: &[u8] = br#"{
  "audio":{"sample_rate":22050}, "espeak":{"voice":"es-419"},
  "num_symbols":256, "num_speakers":1, "phoneme_type":"espeak",
  "phoneme_id_map":{"_":[0],"^":[1],"$":[2]," ":[3],"a":[14],"\u027e":[92,93]}
}"#;

#[test]
fn encodes_ipa_space_and_two_id_symbol_without_allocation() {
    let config = ConfigurationPiper::from_json(SPEECH).unwrap();
    let (_, control) = count_reservations(|| black_box(vec![0_u8; 512]));
    let mut tensor = [-1_i64; 12];
    let (length, reservations) = count_reservations(|| config.write_ids("a ɾ", &mut tensor));
    assert!(control > 0);
    assert_eq!(reservations, 0);
    assert_eq!(length, Ok(10));
    assert_eq!(tensor, [1, 0, 14, 0, 3, 0, 92, 93, 0, 2, -1, -1]);
}

#[test]
fn rejects_input_or_capacity_without_writing_tensor() {
    let config = ConfigurationPiper::from_json(SPEECH).unwrap();
    let mut tensor = [-1_i64; 8];
    for (input_entry, error) in [
        ("", ErrorEncodingPiper::WithoutPhonemes),
        (
            "a ɾ",
            ErrorEncodingPiper::DestinationInsufficient {
                necessary_items: 10,
            },
        ),
        ("☃$", ErrorEncodingPiper::WithoutPhonemes),
    ] {
        assert_eq!(config.write_ids(input_entry, &mut tensor), Err(error));
        assert_eq!(tensor, [-1; 8]);
    }
}

// One unknown sound, or a mark of the sequence, must not silence the rest of the phrase.
#[test]
fn unknown_sounds_and_marks_are_left_out() {
    let config = ConfigurationPiper::from_json(SPEECH).unwrap();
    for (phonemes, expected) in [("ɾ☃", &[1, 0, 92, 93, 0, 2][..]), ("a$", &[1, 0, 14, 0, 2])] {
        let mut tensor = [-1_i64; 8];
        let length = config.write_ids(phonemes, &mut tensor).unwrap();
        assert_eq!(&tensor[..length], expected);
        assert!(tensor[length..].iter().all(|id| *id == -1));
    }
}

// Some vowels are joined in one sound. Without an identifier for it, each vowel is said on its own.
#[test]
fn joined_vowels_are_one_sound() {
    let voice = std::str::from_utf8(SPEECH).unwrap().replacen(
        "\"a\":[14]",
        r#""a":[14],"\u026a":[74],"a\u026a":[160],"vv":[9]"#,
        1,
    );
    let clusters =
        r#"{"vowel_clusters":[["a"],["a","\u026a"],["a","\u026a","a"],["\u026a","\u026a"]],"#;
    let config = ConfigurationPiper::from_json(voice.replacen('{', clusters, 1).as_bytes());
    let config = config.unwrap();
    for (phonemes, expected) in [
        ("aɪ", &[1, 0, 160, 0, 2][..]),
        ("aˈɪa", &[1, 0, 14, 0, 74, 0, 14, 0, 2]),
        ("aɪaɪ", &[1, 0, 160, 0, 160, 0, 2]),
        ("ɪɪa", &[1, 0, 74, 0, 74, 0, 14, 0, 2]),
        ("vva", &[1, 0, 14, 0, 2]),
    ] {
        let mut tensor = [-1_i64; 12];
        let (length, reservations) = count_reservations(|| config.write_ids(phonemes, &mut tensor));
        assert_eq!(reservations, 0);
        assert_eq!(&tensor[..length.unwrap()], expected, "{phonemes}");
    }
}

// The speakers come in the order of their numbers, and one without a name takes its place.
#[test]
fn speakers_keep_their_order() {
    let base = std::str::from_utf8(SPEECH).unwrap();
    let several = base.replacen(
        "\"num_speakers\":1",
        "\"num_speakers\":3,\"speaker_id_map\":{\"M\":0,\"F\":2}",
        1,
    );
    for (voice, expected) in [(several.as_str(), &["M", "2", "F"][..]), (base, &[])] {
        let config = ConfigurationPiper::from_json(voice.as_bytes()).unwrap();
        assert_eq!(config.speakers(), expected);
    }
}

#[test]
fn configuration_preserves_scales_and_applies_omitted_values() {
    let config = ConfigurationPiper::from_json(SPEECH).unwrap();
    let inference = config.inference();
    assert_eq!(inference.noise_generator.to_bits(), 0.667_f32.to_bits());
    assert_eq!(inference.scale_duration.to_bits(), 1.0_f32.to_bits());
    assert_eq!(inference.noise_duration.to_bits(), 0.8_f32.to_bits());
    let explicit_choice = std::str::from_utf8(SPEECH).unwrap().replacen(
        '{',
        r#"{"inference":{"noise_scale":0,"length_scale":0.5,"noise_w":1.25},"#,
        1,
    );
    let config = ConfigurationPiper::from_json(explicit_choice.as_bytes()).unwrap();
    let inference = config.inference();
    assert_eq!(inference.noise_generator.to_bits(), 0.0_f32.to_bits());
    assert_eq!(inference.scale_duration.to_bits(), 0.5_f32.to_bits());
    assert_eq!(inference.noise_duration.to_bits(), 1.25_f32.to_bits());
}

#[test]
fn configuration_rejects_out_of_contract_data() {
    let base = std::str::from_utf8(SPEECH).unwrap();
    for (original, change_event) in [
        ("22050", "0"),
        ("22050", "true"),
        ("22050", "22050, \"sample_rate\":44100"),
        ("[14]", "[14], \"a\":[15]"),
        ("[14]", "[]"),
        ("[14]", "[256]"),
        ("[1]", "[7]"),
        ("\"phoneme_type\":\"espeak\"", "\"phoneme_type\":\"text\""),
        ("\"num_speakers\":1", "\"num_speakers\":0"),
        (
            "\"num_speakers\":1",
            "\"num_speakers\":2,\"speaker_id_map\":{\"F\":2}",
        ),
        (
            "\"num_symbols\":256",
            "\"num_symbols\":256,\"inference\":{\"length_scale\":0}",
        ),
        ("\"a\":[14]", "\"aaaaaaaaa\":[14]"),
    ] {
        assert!(base.contains(original));
        assert!(
            ConfigurationPiper::from_json(base.replacen(original, change_event, 1).as_bytes())
                .is_err(),
            "{change_event}"
        );
    }
}

// The size is checked before reading, so a valid voice with one byte more is refused for its size.
#[test]
fn configuration_has_a_longest_size_and_is_utf8() {
    let mut voice = SPEECH.to_vec();
    voice.resize(MAX_BYTES_JSON, b' ');
    assert!(ConfigurationPiper::from_json(&voice).is_ok());
    voice.push(b' ');
    assert!(matches!(
        ConfigurationPiper::from_json(&voice),
        Err(ErrorConfigurationPiper::LimitJson)
    ));
    assert!(matches!(
        ConfigurationPiper::from_json(&[0xff]),
        Err(ErrorConfigurationPiper::Utf8Invalid)
    ));
}
