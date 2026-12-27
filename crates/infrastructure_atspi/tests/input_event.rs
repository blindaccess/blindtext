//! `siiva{sv}` event decoder checked with messages in bytes.

#![allow(clippy::unwrap_used)]

mod common;

use common::{EventValue, PATH_OBJECT, SENDER, signal_event};
use infrastructure_atspi::input_event::{ErrorEvent, decode_event};
use infrastructure_dbus::{
    Amount, DataFields, DirectoryPath, MessageText, MethodSignature, OrderBytes, StringValue,
    WriterMessage,
};

const COMMANDS: [OrderBytes; 2] = [OrderBytes::Small, OrderBytes::Large];

#[test]
fn decodes_focus_event_properties_in_both_orders() {
    for order in COMMANDS {
        let bytes = signal_event(order, &EventValue::default());
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        let input_event = decode_event(&correspondence).unwrap();
        assert_eq!(input_event.class_kind, "Object");
        assert_eq!(input_event.value_type, "StateChanged");
        assert_eq!(input_event.detail, "focused");
        assert!(!input_event.operating_system);
        assert_eq!((input_event.data1, input_event.data2), (1, 0));
        assert!(matches!(
            input_event.input_value.input_value().unwrap(),
            Amount::I32(7)
        ));
        let object_name = input_event.property("Name").unwrap();
        assert!(matches!(object_name, Some(Amount::StringValue(c)) if c.bytes() == b"Aceptar"));
        assert!(input_event.property("accessible-role").unwrap().is_none());
    }
}

#[test]
fn reference_combines_sender_and_path_without_queries() {
    let bytes = signal_event(OrderBytes::Small, &EventValue::default());
    let input_event = decode_event(&MessageText::decode_message(&bytes).unwrap()).unwrap();
    assert_eq!(input_event.accessible_object.sender, SENDER);
    assert_eq!(
        input_event.accessible_object.file_path,
        "/org/a11y/atspi/accessible/17"
    );
    assert_eq!(
        input_event.accessible_object.to_string(),
        ":1.42/org/a11y/atspi/accessible/17"
    );
}

#[test]
fn gecko_system_suffix_is_removed_from_detail() {
    let event_gecko = EventValue {
        detail: "focused:system",
        ..EventValue::default()
    };
    let bytes = signal_event(OrderBytes::Small, &event_gecko);
    let input_event = decode_event(&MessageText::decode_message(&bytes).unwrap()).unwrap();
    assert_eq!(input_event.detail, "focused");
    assert!(input_event.operating_system);
}

#[test]
fn event_without_properties_leaves_them_empty_without_failing() {
    let without_properties = EventValue {
        properties: &[],
        ..EventValue::default()
    };
    let bytes = signal_event(OrderBytes::Small, &without_properties);
    let input_event = decode_event(&MessageText::decode_message(&bytes).unwrap()).unwrap();
    assert_eq!(input_event.properties().count(), 0);
    assert!(input_event.property("Name").unwrap().is_none());
}

// The Debian registry uses the previous name for Modifiers.
#[test]
fn decodes_registry_modifiers_from_both_interfaces() {
    for interface in ["org.a11y.atspi.Event.Keyboard", "org.a11y.atspi.Keyboard"] {
        let signal = EventValue {
            interface,
            member: "Modifiers",
            detail: "",
            ..EventValue::default()
        };
        let bytes = signal_event(OrderBytes::Small, &signal);
        let message = MessageText::decode_message(&bytes).unwrap();
        let event = decode_event(&message).unwrap();
        assert_eq!(
            (event.class_kind, event.value_type),
            ("Keyboard", "Modifiers")
        );
    }
}

#[test]
fn foreign_interface_is_not_an_event() {
    let unrelated = EventValue {
        interface: "org.freedesktop.DBus",
        ..EventValue::default()
    };
    let bytes = signal_event(OrderBytes::Small, &unrelated);
    let error = decode_event(&MessageText::decode_message(&bytes).unwrap()).unwrap_err();
    assert_eq!(error, ErrorEvent::InterfaceForeign);
}

#[test]
fn event_without_sender_is_rejected() {
    let anonymous = EventValue {
        sender: None,
        ..EventValue::default()
    };
    let bytes = signal_event(OrderBytes::Small, &anonymous);
    let error = decode_event(&MessageText::decode_message(&bytes).unwrap()).unwrap_err();
    assert_eq!(error, ErrorEvent::FieldMissing("el remitente"));
}

#[test]
fn wrong_signature_is_error_not_event() {
    let mut buffer_data = [0_u8; 256];
    let data_fields = DataFields {
        sender: Some(StringValue::of_text(SENDER)),
        ..DataFields::event_signal(
            DirectoryPath::new_instance(PATH_OBJECT).unwrap(),
            "org.a11y.atspi.Event.Object",
            "StateChanged",
            MethodSignature::new_instance(b"s").unwrap(),
        )
    };
    let mut armed =
        WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 4, &data_fields).unwrap();
    armed.message_body().write_string("focused").unwrap();
    let bytes = armed.complete().unwrap();
    let error = decode_event(&MessageText::decode_message(bytes).unwrap()).unwrap_err();
    assert_eq!(error, ErrorEvent::SignatureInvalidates);
}

#[test]
fn truncated_property_value_fails_on_request_not_during_decode() {
    let mut bytes = signal_event(OrderBytes::Small, &EventValue::default());
    // the last text is "Aceptar": its length (4 bytes) sits 12 before the end
    let long_text = bytes.len() - 12;
    bytes[long_text..long_text + 4].copy_from_slice(&0xFFFF_u32.to_le_bytes());
    let correspondence = MessageText::decode_message(&bytes).unwrap();
    let input_event = decode_event(&correspondence).unwrap();
    assert!(input_event.property("Name").is_err());
}
