//! `RegisterEvent` checked in bytes.

#![allow(clippy::unwrap_used)]

use infrastructure_atspi::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_REGISTRY, METHOD_ORG_A11Y_ATSPI_REGISTRY_REGISTER_EVENT,
};
use infrastructure_atspi::registration_events::{SIGNATURE_REGISTER_EVENT, write_register_event};
use infrastructure_dbus::{
    Amount, DataFields, DirectoryPath, ErrorCable, MessageText, MethodSignature, OrderBytes,
    Writer, WriterMessage,
};

fn string(output_result: &mut Vec<u8>, spoken_text: &str) {
    while !output_result.len().is_multiple_of(4) {
        output_result.push(0);
    }
    output_result.extend_from_slice(&u32::try_from(spoken_text.len()).unwrap().to_le_bytes());
    output_result.extend_from_slice(spoken_text.as_bytes());
    output_result.push(0);
}

#[test]
fn writes_exact_body_bytes() {
    let mut buffer_data = [0xAA_u8; 128];
    let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Small);
    write_register_event(
        &mut output_writer,
        "object:text-caret-moved",
        &["name", "role"],
        "",
    )
    .unwrap();
    let mut anticipated = Vec::new();
    string(&mut anticipated, "object:text-caret-moved");
    // lista as: byte length of the two texts with their padding
    while !anticipated.len().is_multiple_of(4) {
        anticipated.push(0);
    }
    let mut elements = Vec::new();
    string(&mut elements, "name");
    string(&mut elements, "role");
    anticipated.extend_from_slice(&u32::try_from(elements.len()).unwrap().to_le_bytes());
    anticipated.extend_from_slice(&elements);
    string(&mut anticipated, "");
    assert_eq!(output_writer.written(), anticipated.as_slice());
}

#[test]
fn empty_list_has_zero_length() {
    let mut buffer_data = [0xAA_u8; 64];
    let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Small);
    write_register_event(&mut output_writer, "focus:", &[], ":1.7").unwrap();
    let mut anticipated = Vec::new();
    string(&mut anticipated, "focus:");
    while !anticipated.len().is_multiple_of(4) {
        anticipated.push(0);
    }
    anticipated.extend_from_slice(&0_u32.to_le_bytes());
    string(&mut anticipated, ":1.7");
    assert_eq!(output_writer.written(), anticipated.as_slice());
}

#[test]
fn complete_message_decodes_with_its_signature() {
    let mut buffer_data = [0_u8; 256];
    let data_fields = DataFields::call_method(
        Some("org.a11y.atspi.Registry"),
        DirectoryPath::new_instance(b"/org/a11y/atspi/registry").unwrap(),
        INTERFACE_ORG_A11Y_ATSPI_REGISTRY,
        METHOD_ORG_A11Y_ATSPI_REGISTRY_REGISTER_EVENT,
        MethodSignature::new_instance(SIGNATURE_REGISTER_EVENT.as_bytes()).unwrap(),
    );
    let mut correspondence =
        WriterMessage::call_method(&mut buffer_data, OrderBytes::Small, 3, &data_fields).unwrap();
    write_register_event(
        correspondence.message_body(),
        "window:activate",
        &["Name"],
        "",
    )
    .unwrap();
    let length = correspondence.complete().unwrap().len();
    let correspondence = MessageText::decode_message(&buffer_data[..length]).unwrap();
    let input_values: Vec<_> = correspondence.input_values().map(Result::unwrap).collect();
    assert_eq!(input_values.len(), 3);
    let Amount::StringValue(input_event) = &input_values[0] else {
        panic!("{:?}", input_values[0]);
    };
    assert_eq!(input_event.spoken_text().unwrap(), "window:activate");
    let Amount::List(listing) = &input_values[1] else {
        panic!("{:?}", input_values[1]);
    };
    assert_eq!(listing.clone().count(), 1);
}

#[test]
fn embedded_nul_or_insufficient_space_returns_error() {
    let mut buffer_data = [0_u8; 64];
    let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Small);
    assert_eq!(
        write_register_event(&mut output_writer, "ob\0ject", &[], ""),
        Err(ErrorCable::NulInString)
    );
    let mut buffer_data = [0_u8; 8];
    let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Small);
    assert!(matches!(
        write_register_event(&mut output_writer, "object:", &["a"], ""),
        Err(ErrorCable::BufferInsufficient { .. })
    ));
}

#[test]
fn unregistration_writes_two_strings() {
    use infrastructure_atspi::registration_events::{
        SIGNATURE_UNREGISTER_EVENT, write_unregister_event,
    };
    let mut buffer_data = [0xAA_u8; 64];
    let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Small);
    write_unregister_event(&mut output_writer, "object:x").unwrap();
    let mut anticipated = Vec::new();
    string(&mut anticipated, "object:x");
    string(&mut anticipated, "");
    assert_eq!(SIGNATURE_UNREGISTER_EVENT, "ss");
    assert_eq!(output_writer.written(), anticipated.as_slice());
}
