//! state bit table and conversion of the two integers of `GetState`.

#![allow(clippy::unwrap_used)]

use domain::{State, StateSet};
use infrastructure_atspi::states::{
    ALIAS_STATE_DEFAULT, AMOUNT_STATES, TABLE_STATES, integers_from_set, set_from_integers,
    set_from_list, state_of_value,
};
use infrastructure_dbus::{OrderBytes, Reader, TypeUnique, Writer};
use std::fs;
use std::path::Path;

/// entries of the list in the states section of the reference.
fn states_of_the_reference() -> Vec<(u32, String)> {
    let file_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/referencia/04-atspi-enumeraciones.md");
    let spoken_text = fs::read_to_string(file_path).unwrap();
    let section_body = spoken_text.split("## estados").nth(1).unwrap();
    let section_body = section_body.split("\n## ").next().unwrap();
    section_body
        .lines()
        .filter_map(|text_line| {
            let remainder = text_line.strip_prefix("- ")?;
            let (input_value, remainder) = remainder.split_once(": `")?;
            let (object_name, _) = remainder.split_once('`')?;
            Some((input_value.parse().unwrap(), object_name.to_string()))
        })
        .collect()
}

#[test]
fn table_matches_reference() {
    let reference = states_of_the_reference();
    assert_eq!(reference.len(), AMOUNT_STATES + 1);
    for (anticipated, (input_value, object_name)) in reference.iter().zip(TABLE_STATES) {
        assert_eq!(
            (anticipated.0, anticipated.1.as_str()),
            (input_value, object_name)
        );
    }
    let alias = reference.last().unwrap();
    assert_eq!((alias.0, alias.1.as_str()), ALIAS_STATE_DEFAULT);
}

#[test]
fn each_table_state_exists_in_domain_with_same_value() {
    for (input_value, object_name) in TABLE_STATES {
        let current_status = state_of_value(input_value).unwrap_or_else(|| panic!("{object_name}"));
        assert_eq!(current_status.item_index(), input_value, "{object_name}");
    }
    assert_eq!(state_of_value(u32::try_from(AMOUNT_STATES).unwrap()), None);
}

#[test]
fn two_integers_form_64_bit_set() {
    // low: focused (12) and focusable (11); high: read-only (43 = 32 + 11)
    let item_set = set_from_integers((1 << 12) | (1 << 11), 1 << 11);
    assert!(item_set.includes(State::Focused));
    assert!(item_set.includes(State::Focusable));
    assert!(item_set.includes(State::OnlyReading));
    assert!(!item_set.includes(State::Editable));
}

#[test]
fn round_trip_preserves_unknown_bits() {
    let item_set = set_from_integers(0xFFFF_FFFF, 0x8000_0001);
    assert_eq!(item_set.bits(), 0x8000_0001_FFFF_FFFF);
    assert_eq!(integers_from_set(item_set), (0xFFFF_FFFF, 0x8000_0001));
    assert!(item_set.contains_index(63));
    assert_eq!(integers_from_set(StateSet::default()), (0, 0));
}

fn list_of_integers(input_values: &[u32]) -> Vec<u8> {
    let mut buffer_data = [0_u8; 64];
    let mut e = Writer::new_item(&mut buffer_data, OrderBytes::Small);
    let mark = e.open_list(TypeUnique::new_item(b"u").unwrap()).unwrap();
    for input_value in input_values {
        e.write_u32(*input_value).unwrap();
    }
    e.close_list(mark).unwrap();
    e.written().to_vec()
}

fn transform(bytes: &[u8]) -> Result<StateSet, infrastructure_dbus::ErrorCable> {
    let mut reader = Reader::new_item(bytes, OrderBytes::Small);
    let listing = reader.read_list(TypeUnique::new_item(b"au").unwrap())?;
    set_from_list(listing)
}

#[test]
fn get_state_au_list_is_converted() {
    let bytes = list_of_integers(&[1 << 12, 1 << 11]);
    let item_set = transform(&bytes).unwrap();
    assert!(item_set.includes(State::Focused));
    assert!(item_set.includes(State::OnlyReading));
}

#[test]
fn short_list_defaults_to_zero_and_long_list_is_trimmed() {
    assert_eq!(transform(&list_of_integers(&[])).unwrap().bits(), 0);
    assert_eq!(transform(&list_of_integers(&[5])).unwrap().bits(), 5);
    assert_eq!(
        transform(&list_of_integers(&[1, 2, 3])).unwrap().bits(),
        (2 << 32) | 1
    );
}

#[test]
fn truncated_list_returns_error_without_panic() {
    let mut bytes = list_of_integers(&[1, 2]);
    // the declared length exceeds what is there
    bytes.truncate(bytes.len() - 3);
    assert!(transform(&bytes).is_err());
}
