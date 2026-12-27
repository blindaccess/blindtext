//! address of the accessibility bus: environment and reply of `GetAddress` in bytes.

#![allow(clippy::unwrap_used)]

mod common;

use common::return_with_text;
use infrastructure_atspi::bus_address::{decode_response_direction, direction_from_environment};
use infrastructure_dbus::{ErrorResponse, MessageText, OrderBytes};

#[test]
fn set_variable_takes_precedence_and_empty_value_counts_as_absent() {
    let direction_value = "unix:path=/run/user/1000/at-spi/bus_0,guid=ab";
    assert_eq!(
        direction_from_environment(Some(direction_value)),
        Some(direction_value)
    );
    assert_eq!(direction_from_environment(Some("")), None);
    assert_eq!(direction_from_environment(Some("  ")), None);
    assert_eq!(direction_from_environment(None), None);
}

#[test]
fn decodes_response_address_in_both_byte_orders() {
    for order in [OrderBytes::Small, OrderBytes::Large] {
        let bytes = return_with_text(order, "unix:path=/tmp/at-spi/bus_0");
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert_eq!(
            decode_response_direction(&correspondence).unwrap(),
            "unix:path=/tmp/at-spi/bus_0"
        );
    }
}

#[test]
fn signal_is_not_a_reply() {
    let bytes = common::signal_event(OrderBytes::Small, &common::EventValue::default());
    let correspondence = MessageText::decode_message(&bytes).unwrap();
    assert_eq!(
        decode_response_direction(&correspondence).unwrap_err(),
        ErrorResponse::NoIsResponse
    );
}
