//! checks the Piper tensor with the destination owned by the caller.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

use ffi_linux::{AllocatorCounter, count_reservations};
use infrastructure_speech::piper::{ConfigurationPiper, ErrorEncodingPiper};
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
    let config = ConfigurationPiper::desde_json(SPEECH).unwrap();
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
    let config = ConfigurationPiper::desde_json(SPEECH).unwrap();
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
    let config = ConfigurationPiper::desde_json(SPEECH).unwrap();
    for (phonemes, expected) in [("ɾ☃", &[1, 0, 92, 93, 0, 2][..]), ("a$", &[1, 0, 14, 0, 2])] {
        let mut tensor = [-1_i64; 8];
        let length = config.write_ids(phonemes, &mut tensor).unwrap();
        assert_eq!(&tensor[..length], expected);
        assert!(tensor[length..].iter().all(|id| *id == -1));
    }
}

#[test]
fn configuration_preserves_scales_and_applies_omitted_values() {
    let config = ConfigurationPiper::desde_json(SPEECH).unwrap();
    let inference = config.inference();
    assert_eq!(inference.noise_generator.to_bits(), 0.667_f32.to_bits());
    assert_eq!(inference.scale_duration.to_bits(), 1.0_f32.to_bits());
    assert_eq!(inference.noise_duration.to_bits(), 0.8_f32.to_bits());
    let explicit_choice = std::str::from_utf8(SPEECH).unwrap().replacen(
        '{',
        r#"{"inference":{"noise_scale":0,"length_scale":0.5,"noise_w":1.25},"#,
        1,
    );
    let config = ConfigurationPiper::desde_json(explicit_choice.as_bytes()).unwrap();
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
        ("espeak\"", "text\""),
        ("\"num_speakers\":1", "\"num_speakers\":2"),
        (
            "\"num_symbols\":256",
            "\"num_symbols\":256,\"inference\":{\"length_scale\":0}",
        ),
        ("\"a\":[14]", "\"aa\":[14]"),
    ] {
        assert!(base.contains(original));
        assert!(
            ConfigurationPiper::desde_json(base.replacen(original, change_event, 1).as_bytes())
                .is_err(),
            "{change_event}"
        );
    }
    assert!(ConfigurationPiper::desde_json(&vec![b' '; 65_537]).is_err());
    assert!(ConfigurationPiper::desde_json(&[0xff]).is_err());
}
