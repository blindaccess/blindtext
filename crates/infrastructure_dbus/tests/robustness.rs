//! Everything that arrives is untrusted: random bytes and corrupted messages never break the
//! reader.

mod common;

use common::{response_get_items, signal_state_changed, traversal::exercise_decoder};
use infrastructure_dbus::{MessageText, OrderBytes};
use proptest::prelude::*;

// Provide valid messages in both byte orders for mutation tests.
fn messages_valid() -> [Vec<u8>; 4] {
    [
        signal_state_changed(OrderBytes::Small),
        signal_state_changed(OrderBytes::Large),
        response_get_items(OrderBytes::Small),
        response_get_items(OrderBytes::Large),
    ]
}

// Exercise the recorded seeds through the exact entry point used by libFuzzer.
#[test]
fn recorded_seeds_reach_the_fuzz_decoder() {
    let recordings: [&[u8]; 6] = [
        include_bytes!("recorded/gtk4/registration.dbus"),
        include_bytes!("recorded/gtk4/focus.dbus"),
        include_bytes!("recorded/firefox/registration.dbus"),
        include_bytes!("recorded/firefox/focus.dbus"),
        include_bytes!("recorded/chromium/registration.dbus"),
        include_bytes!("recorded/chromium/focus.dbus"),
    ];
    for recording in recordings {
        assert!(MessageText::decode_message(recording).is_ok());
        exercise_decoder(recording);
    }
}

#[test]
fn corrupting_any_byte_with_any_value_never_crashes() {
    for original in messages_valid() {
        let mut project_data = original.clone();
        for item_position in 0..project_data.len() {
            let before = project_data[item_position];
            for input_value in 0..=u8::MAX {
                project_data[item_position] = input_value;
                exercise_decoder(&project_data);
            }
            project_data[item_position] = before;
        }
        assert_eq!(project_data, original);
    }
}

#[test]
fn message_truncation_at_any_byte_never_panics() {
    for original in messages_valid() {
        for length in 0..original.len() {
            exercise_decoder(&original[..length]);
            assert!(MessageText::decode_message(&original[..length]).is_err());
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn bytes_to_the_random_never_break(project_data in prop::collection::vec(any::<u8>(), 0..512)) {
        exercise_decoder(&project_data);
    }

    /// Random bytes with a plausible fixed header, so that they pass the first gate.
    #[test]
    fn header_plausible_with_fields_to_the_random_never_breaks(
        value_type in 1_u8..=5,
        message_body in 0_u32..256,
        data_fields in 0_u32..256,
        remainder in prop::collection::vec(any::<u8>(), 0..512),
    ) {
        for (mark, lengths) in [
            (b'l', [message_body.to_le_bytes(), 1_u32.to_le_bytes(), data_fields.to_le_bytes()]),
            (b'B', [message_body.to_be_bytes(), 1_u32.to_be_bytes(), data_fields.to_be_bytes()]),
        ] {
            let mut project_data = vec![mark, value_type, 0, 1];
            project_data.extend(lengths.iter().flatten());
            project_data.extend_from_slice(&remainder);
            exercise_decoder(&project_data);
        }
    }

    #[test]
    fn a_message_valid_with_various_bytes_changed_never_breaks(
        item_index in 0_usize..4,
        changes in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..8),
    ) {
        let mut project_data = messages_valid()[item_index].clone();
        for (item_position, input_value) in changes {
            let item_position = item_position.index(project_data.len());
            project_data[item_position] = input_value;
        }
        exercise_decoder(&project_data);
    }
}
