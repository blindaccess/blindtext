//! messages in bytes shared by the event and application tests.

#[cfg(target_os = "linux")]
#[path = "../tests/common/private_bus.rs"]
pub(crate) mod private_bus;

#[cfg(target_os = "linux")]
#[path = "../tests/common/fake_peer.rs"]
pub(crate) mod fake_peer;

#[cfg(target_os = "linux")]
#[path = "../../infrastructure_dbus/tests/common/address.rs"]
pub(crate) mod address;

use infrastructure_dbus::{
    DataFields, DirectoryPath, MethodSignature, OrderBytes, StringValue, TypeUnique, WriterMessage,
};

fn object_path(path: &str) -> DirectoryPath<'_> {
    DirectoryPath::new(path.as_bytes()).unwrap()
}

/// event `siiva{sv}`, with its class and its type, its application and its object; with `child` the value is a reference `(so)`, without it an integer.
pub(crate) fn event_bytes(
    [class_kind, value_type]: [&str; 2],
    [sender, accessible_object]: [&str; 2],
    detail: &str,
    data1: i32,
    child: Option<(&str, &str)>,
) -> Vec<u8> {
    let mut buffer_data = vec![0_u8; 1024];
    let interface = format!("org.a11y.atspi.Event.{class_kind}");
    let data_fields = DataFields {
        sender: Some(StringValue::of_text(sender)),
        ..DataFields::event_signal(
            object_path(accessible_object),
            &interface,
            value_type,
            MethodSignature::new(b"siiva{sv}").unwrap(),
        )
    };
    let mut correspondence =
        WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 1, &data_fields).unwrap();
    let message_body = correspondence.message_body();
    message_body.write_string(detail).unwrap();
    message_body.write_i32(data1).unwrap();
    message_body.write_i32(0).unwrap();
    if let Some((bus, path_child)) = child {
        message_body
            .open_variant(TypeUnique::new(b"(so)").unwrap())
            .unwrap();
        message_body.open_structure().unwrap();
        message_body.write_string(bus).unwrap();
        message_body.write_path(object_path(path_child)).unwrap();
        message_body.close_structure();
    } else {
        message_body
            .open_variant(TypeUnique::new(b"i").unwrap())
            .unwrap();
        message_body.write_i32(0).unwrap();
    }
    message_body.close_variant();
    let listing = message_body
        .open_list(TypeUnique::new(b"(sv)").unwrap())
        .unwrap();
    message_body.close_list(listing).unwrap();
    correspondence.complete().unwrap().to_vec()
}

/// `Socket.Available`: body `(so)`.
pub(crate) fn socket_available(sender: &str, bus: &str) -> Vec<u8> {
    let mut buffer_data = vec![0_u8; 512];
    let data_fields = DataFields {
        sender: Some(StringValue::of_text(sender)),
        ..DataFields::event_signal(
            object_path("/org/a11y/atspi/accessible/root"),
            "org.a11y.atspi.Socket",
            "Available",
            MethodSignature::new(b"(so)").unwrap(),
        )
    };
    let mut correspondence =
        WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 1, &data_fields).unwrap();
    let message_body = correspondence.message_body();
    message_body.open_structure().unwrap();
    message_body.write_string(bus).unwrap();
    message_body
        .write_path(object_path("/org/a11y/atspi/accessible/root"))
        .unwrap();
    message_body.close_structure();
    correspondence.complete().unwrap().to_vec()
}

/// `NameOwnerChanged`: body `sss`.
pub(crate) fn owner_changed(object_name: &str, former: &str, new_item: &str) -> Vec<u8> {
    let mut buffer_data = vec![0_u8; 512];
    let data_fields = DataFields {
        sender: Some(StringValue::of_text("org.freedesktop.DBus")),
        ..DataFields::event_signal(
            object_path("/org/freedesktop/DBus"),
            "org.freedesktop.DBus",
            "NameOwnerChanged",
            MethodSignature::new(b"sss").unwrap(),
        )
    };
    let mut correspondence =
        WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 1, &data_fields).unwrap();
    let message_body = correspondence.message_body();
    message_body.write_string(object_name).unwrap();
    message_body.write_string(former).unwrap();
    message_body.write_string(new_item).unwrap();
    correspondence.complete().unwrap().to_vec()
}
