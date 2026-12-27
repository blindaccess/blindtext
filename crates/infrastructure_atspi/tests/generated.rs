//! the generated code compiles against `infraestructura_dbus` and handles bytes correctly.

#![allow(clippy::unwrap_used)]

use infrastructure_atspi::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_TEXT, METHOD_ORG_A11Y_ATSPI_TEXT_GET_STRING_AT_OFFSET,
};
use infrastructure_atspi::generated::properties::{
    read_property_org_a11y_atspi_accessible_child_count,
    read_property_org_a11y_atspi_accessible_name, write_request_get_org_a11y_atspi_accessible_name,
};
use infrastructure_atspi::generated::requests::write_request_org_a11y_atspi_text_get_string_at_offset;
use infrastructure_atspi::generated::responses::read_response_org_a11y_atspi_text_get_string_at_offset;
use infrastructure_dbus::{ErrorCable, OrderBytes, Reader, TypeUnique, Writer};

#[test]
fn constants_use_names_from_xml() {
    assert_eq!(INTERFACE_ORG_A11Y_ATSPI_TEXT, "org.a11y.atspi.Text");
    assert_eq!(
        METHOD_ORG_A11Y_ATSPI_TEXT_GET_STRING_AT_OFFSET,
        "GetStringAtOffset"
    );
}

#[test]
fn generated_request_writes_wire_bytes() {
    let mut buffer_data = [0xAA_u8; 16];
    let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Small);
    write_request_org_a11y_atspi_text_get_string_at_offset(&mut output_writer, -2, 3).unwrap();
    assert_eq!(
        output_writer.written(),
        [0xFE, 0xFF, 0xFF, 0xFF, 3, 0, 0, 0].as_slice()
    );
}

#[test]
fn generated_request_fails_when_buffer_is_too_small() {
    let mut buffer_data = [0_u8; 5];
    let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Small);
    let error = write_request_org_a11y_atspi_text_get_string_at_offset(&mut output_writer, 1, 2)
        .unwrap_err();
    assert!(matches!(error, ErrorCable::BufferInsufficient { .. }));
}

#[test]
fn generated_reply_is_decoded_from_handcrafted_bytes() {
    // "hola", 1, 5
    let message_body = [
        4, 0, 0, 0, b'h', b'o', b'l', b'a', 0, 0, 0, 0, 1, 0, 0, 0, 5, 0, 0, 0,
    ];
    let mut reader = Reader::new_item(&message_body, OrderBytes::Small);
    let (spoken_text, startup_state, end_point) =
        read_response_org_a11y_atspi_text_get_string_at_offset(&mut reader).unwrap();
    assert_eq!((spoken_text, startup_state, end_point), ("hola", 1, 5));
}

#[test]
fn truncated_response_returns_error_without_panic() {
    let message_body = [4, 0, 0, 0, b'h', b'o'];
    let mut reader = Reader::new_item(&message_body, OrderBytes::Small);
    assert!(read_response_org_a11y_atspi_text_get_string_at_offset(&mut reader).is_err());
}

#[test]
fn property_request_writes_interface_and_name() {
    let mut buffer_data = [0_u8; 64];
    let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Small);
    write_request_get_org_a11y_atspi_accessible_name(&mut output_writer).unwrap();
    let mut anticipated = Vec::new();
    for spoken_text in ["org.a11y.atspi.Accessible", "Name"] {
        while anticipated.len() % 4 != 0 {
            anticipated.push(0);
        }
        anticipated.extend_from_slice(&u32::try_from(spoken_text.len()).unwrap().to_le_bytes());
        anticipated.extend_from_slice(spoken_text.as_bytes());
        anticipated.push(0);
    }
    assert_eq!(output_writer.written(), anticipated.as_slice());
}

fn variant_of_string(spoken_text: &str) -> Vec<u8> {
    let mut buffer_data = [0_u8; 64];
    let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Small);
    output_writer
        .open_variant(TypeUnique::new_item(b"s").unwrap())
        .unwrap();
    output_writer.write_string(spoken_text).unwrap();
    output_writer.close_variant();
    output_writer.written().to_vec()
}

#[test]
fn generated_property_reads_variant() {
    let bytes = variant_of_string("boton");
    let mut reader = Reader::new_item(&bytes, OrderBytes::Small);
    let object_name = read_property_org_a11y_atspi_accessible_name(&mut reader).unwrap();
    assert_eq!(object_name, Some("boton"));
}

#[test]
fn property_with_wrong_type_is_discarded_without_failure() {
    // the name arrives as an integer: this is not what is documented
    let mut buffer_data = [0_u8; 32];
    let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Small);
    output_writer
        .open_variant(TypeUnique::new_item(b"u").unwrap())
        .unwrap();
    output_writer.write_u32(7).unwrap();
    output_writer.close_variant();
    let bytes = output_writer.written().to_vec();
    let mut reader = Reader::new_item(&bytes, OrderBytes::Small);
    assert_eq!(
        read_property_org_a11y_atspi_accessible_name(&mut reader),
        Ok(None)
    );
    assert_eq!(reader.remaining(), 0);
}

#[test]
fn corrupt_property_body_returns_error() {
    let mut reader = Reader::new_item(&[1, b'i'], OrderBytes::Small);
    assert!(read_property_org_a11y_atspi_accessible_child_count(&mut reader).is_err());
}
