//! test messages built with the wire writer, to check the byte decoders.

#![allow(dead_code, clippy::unwrap_used)]

#[cfg(target_os = "linux")]
#[path = "../../../infrastructure_dbus/tests/common/address.rs"]
mod address;

use infrastructure_dbus::{
    DataFields, DirectoryPath, Flags, MethodSignature, OrderBytes, StringValue, TypeMessage,
    TypeUnique, WriterMessage,
};

/// A production connection and the test's end of the same socket. The folder is new, so nothing of
/// anybody is in the way.
#[cfg(target_os = "linux")]
pub fn couple(
    timeout: std::time::Duration,
) -> (
    infrastructure_dbus::ConnectionUnix,
    std::os::unix::net::UnixStream,
) {
    let folder = tempfile::tempdir().unwrap();
    let file_path = folder.path().join("bus.sock");
    let server = std::os::unix::net::UnixListener::bind(&file_path).unwrap();
    let address = address::unix_path_address(&file_path);
    let deadline = std::time::Instant::now() + timeout;
    let mut connection =
        infrastructure_dbus::ConnectionUnix::establish_connection(&address, deadline).unwrap();
    let (peer, _) = server.accept().unwrap();
    assert!(connection.confirm_connection().unwrap());
    (connection, peer)
}

pub const SENDER: &str = ":1.42";
pub const PATH_OBJECT: &[u8] = b"/org/a11y/atspi/accessible/17";

/// what the event that is built carries.
pub struct EventValue<'a> {
    pub interface: &'a str,
    pub member: &'a str,
    pub sender: Option<&'a str>,
    pub path: &'a [u8],
    pub signature: &'a [u8],
    pub detail: &'a str,
    /// Text of the value. Without it the value is a number.
    pub text: Option<&'a str>,
    pub properties: &'a [(&'a str, &'a str)],
}

impl Default for EventValue<'_> {
    fn default() -> Self {
        Self {
            interface: "org.a11y.atspi.Event.Object",
            member: "StateChanged",
            sender: Some(SENDER),
            path: PATH_OBJECT,
            signature: b"siiva{sv}",
            detail: "focused",
            text: None,
            properties: &[("Name", "Aceptar")],
        }
    }
}

/// builds the signal with body `siiva{sv}`: detail, 1, 0, the text or the number 7, and the
/// properties.
pub fn signal_event(order: OrderBytes, input_event: &EventValue<'_>) -> Vec<u8> {
    signal_event_with_place(order, input_event, 2048)
}

/// same as `senal_evento`, with a build buffer of the requested size.
pub fn signal_event_with_place(
    order: OrderBytes,
    input_event: &EventValue<'_>,
    place: usize,
) -> Vec<u8> {
    let mut buffer_data = vec![0_u8; place];
    let mut data_fields = DataFields::event_signal(
        DirectoryPath::new_instance(input_event.path).unwrap(),
        input_event.interface,
        input_event.member,
        MethodSignature::new_instance(input_event.signature).unwrap(),
    );
    data_fields.sender = input_event.sender.map(StringValue::of_text);
    let mut correspondence =
        WriterMessage::event_signal(&mut buffer_data, order, 9, &data_fields).unwrap();
    let message_body = correspondence.message_body();
    message_body.write_string(input_event.detail).unwrap();
    message_body.write_i32(1).unwrap();
    message_body.write_i32(0).unwrap();
    let value_type: &[u8] = if input_event.text.is_some() {
        b"s"
    } else {
        b"i"
    };
    message_body
        .open_variant(TypeUnique::new_item(value_type).unwrap())
        .unwrap();
    match input_event.text {
        Some(text) => message_body.write_string(text).unwrap(),
        None => message_body.write_i32(7).unwrap(),
    }
    message_body.close_variant();
    let listing = message_body
        .open_list(TypeUnique::new_item(b"(sv)").unwrap())
        .unwrap();
    for (keycode, input_value) in input_event.properties {
        message_body.open_structure().unwrap();
        message_body.write_string(keycode).unwrap();
        message_body
            .open_variant(TypeUnique::new_item(b"s").unwrap())
            .unwrap();
        message_body.write_string(input_value).unwrap();
        message_body.close_variant();
        message_body.close_structure();
    }
    message_body.close_list(listing).unwrap();
    correspondence.complete().unwrap().to_vec()
}

/// builds the method return with a single text, like the reply of `GetAddress`.
pub fn return_with_text(order: OrderBytes, spoken_text: &str) -> Vec<u8> {
    let mut buffer_data = vec![0_u8; 512];
    let data_fields = DataFields {
        serial_response: Some(3),
        signature: Some(MethodSignature::new_instance(b"s").unwrap()),
        ..DataFields::default()
    };
    let mut correspondence = WriterMessage::new_item(
        &mut buffer_data,
        order,
        TypeMessage::ReturnMethod,
        Flags::default(),
        5,
        &data_fields,
    )
    .unwrap();
    correspondence
        .message_body()
        .write_string(spoken_text)
        .unwrap();
    correspondence.complete().unwrap().to_vec()
}
