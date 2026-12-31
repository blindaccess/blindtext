//! cache and event messages with real values to test the mirror.

#![allow(dead_code, clippy::unwrap_used)]

use infrastructure_dbus::{
    DataFields, DirectoryPath, MethodSignature, OrderBytes, StringValue, TypeUnique, Writer,
    WriterMessage,
};

pub const BUS: &str = ":1.5";
pub const ROOT: &str = "/org/a11y/atspi/accessible/root";
pub const NULL: &str = "/org/a11y/atspi/null";

/// a cache card.
#[derive(Clone)]
pub struct EntryRecord<'a> {
    pub bus: &'a str,
    pub file_path: &'a str,
    pub bus_parent: &'a str,
    pub path_parent: &'a str,
    pub item_index: i32,
    pub children: i32,
    pub interfaces: &'a [&'a str],
    pub object_name: &'a str,
    pub role: u32,
    pub details: &'a str,
    pub states: [u32; 2],
}

impl<'a> EntryRecord<'a> {
    pub fn new(file_path: &'a str, path_parent: &'a str) -> Self {
        Self {
            bus: BUS,
            file_path,
            bus_parent: BUS,
            path_parent,
            item_index: 0,
            children: 0,
            interfaces: &["org.a11y.atspi.Accessible"],
            object_name: "",
            role: 43,
            details: "",
            states: [0, 0],
        }
    }
}

fn value_type(spoken_text: &str) -> TypeUnique<'_> {
    TypeUnique::new(spoken_text.as_bytes()).unwrap()
}

fn reference(e: &mut Writer<'_>, bus: &str, file_path: &str) {
    e.open_structure().unwrap();
    e.write_string(bus).unwrap();
    e.write_path(DirectoryPath::new(file_path.as_bytes()).unwrap())
        .unwrap();
    e.close_structure();
}

fn index_card(e: &mut Writer<'_>, f: &EntryRecord<'_>, former: bool) {
    e.open_structure().unwrap();
    reference(e, f.bus, f.file_path);
    reference(e, f.bus, ROOT);
    reference(e, f.bus_parent, f.path_parent);
    if former {
        let mark = e.open_list(value_type("(so)")).unwrap();
        for n in 0..f.children {
            reference(e, f.bus, &format!("{}/h{n}", f.file_path));
        }
        e.close_list(mark).unwrap();
    } else {
        e.write_i32(f.item_index).unwrap();
        e.write_i32(f.children).unwrap();
    }
    let mark = e.open_list(value_type("s")).unwrap();
    for interface in f.interfaces {
        e.write_string(interface).unwrap();
    }
    e.close_list(mark).unwrap();
    e.write_string(f.object_name).unwrap();
    e.write_u32(f.role).unwrap();
    e.write_string(f.details).unwrap();
    let mark = e.open_list(value_type("u")).unwrap();
    e.write_u32(f.states[0]).unwrap();
    e.write_u32(f.states[1]).unwrap();
    e.close_list(mark).unwrap();
    e.close_structure();
}

/// `GetItems` reply with the given cards, in the new or the old Qt signature.
pub fn items(cards: &[EntryRecord<'_>], former: bool) -> Vec<u8> {
    let signature = if former {
        "a((so)(so)(so)a(so)assusau)"
    } else {
        "a((so)(so)(so)iiassusau)"
    };
    let mut buffer_data = vec![0_u8; 64 * 1024];
    let data_fields = DataFields::event_signal(
        DirectoryPath::new(b"/org/a11y/atspi/cache").unwrap(),
        "org.a11y.atspi.Cache",
        "GetItems",
        MethodSignature::new(signature.as_bytes()).unwrap(),
    );
    let mut correspondence =
        WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 1, &data_fields).unwrap();
    let message_body = correspondence.message_body();
    let mark = message_body.open_list(value_type(&signature[1..])).unwrap();
    for f in cards {
        index_card(message_body, f, former);
    }
    message_body.close_list(mark).unwrap();
    correspondence.complete().unwrap().to_vec()
}

/// Signal `AddAccessible`.
pub fn add_to_end(f: &EntryRecord<'_>) -> Vec<u8> {
    let mut buffer_data = vec![0_u8; 8192];
    let mut data_fields = DataFields::event_signal(
        DirectoryPath::new(b"/org/a11y/atspi/cache").unwrap(),
        "org.a11y.atspi.Cache",
        "AddAccessible",
        MethodSignature::new(b"((so)(so)(so)iiassusau)").unwrap(),
    );
    data_fields.sender = Some(StringValue::of_text(f.bus));
    let mut correspondence =
        WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 2, &data_fields).unwrap();
    index_card(correspondence.message_body(), f, false);
    correspondence.complete().unwrap().to_vec()
}

/// Signal `RemoveAccessible`.
pub fn remove_from(bus: &str, file_path: &str) -> Vec<u8> {
    remove_with(b"(so)", bus, file_path)
}

/// The same signal with another signature: a number inside the reference, or after it.
pub fn remove_with(signature: &'static [u8], bus: &str, file_path: &str) -> Vec<u8> {
    let mut buffer_data = vec![0_u8; 1024];
    let mut data_fields = DataFields::event_signal(
        DirectoryPath::new(b"/org/a11y/atspi/cache").unwrap(),
        "org.a11y.atspi.Cache",
        "RemoveAccessible",
        MethodSignature::new(signature).unwrap(),
    );
    data_fields.sender = Some(StringValue::of_text(bus));
    let mut correspondence =
        WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 3, &data_fields).unwrap();
    let body = correspondence.message_body();
    if signature == b"(soi)" {
        body.open_structure().unwrap();
        body.write_string(bus).unwrap();
        body.write_path(DirectoryPath::new(file_path.as_bytes()).unwrap())
            .unwrap();
        body.write_i32(7).unwrap();
        body.close_structure();
    } else {
        reference(body, bus, file_path);
    }
    if signature == b"(so)i" {
        body.write_i32(7).unwrap();
    }
    correspondence.complete().unwrap().to_vec()
}

/// `Ready` signal, without body.
pub fn listing(bus: &str) -> Vec<u8> {
    let mut buffer_data = vec![0_u8; 512];
    let mut data_fields = DataFields::event_signal(
        DirectoryPath::new(b"/org/a11y/atspi/cache").unwrap(),
        "org.a11y.atspi.Cache",
        "Ready",
        MethodSignature::new(b"").unwrap(),
    );
    data_fields.sender = Some(StringValue::of_text(bus));
    let correspondence =
        WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 4, &data_fields).unwrap();
    correspondence.complete().unwrap().to_vec()
}

/// the value of an event's variant.
#[derive(Clone, Copy)]
pub enum ValueEvent<'a> {
    Integer(i32),
    Natural(u32),
    TextContent(&'a str),
    Reference(&'a str, &'a str),
}

/// an `siiva{sv}` event with empty properties.
pub struct EventTest<'a> {
    pub bus: &'a str,
    pub file_path: &'a str,
    pub class_kind: &'a str,
    pub value_type: &'a str,
    pub detail: &'a str,
    pub data1: i32,
    pub input_value: ValueEvent<'a>,
}

impl<'a> EventTest<'a> {
    pub fn accessible_object(
        file_path: &'a str,
        class_kind: &'a str,
        value_type: &'a str,
        detail: &'a str,
    ) -> Self {
        Self {
            bus: BUS,
            file_path,
            class_kind,
            value_type,
            detail,
            data1: 0,
            input_value: ValueEvent::Integer(0),
        }
    }

    pub fn with(mut self, data1: i32, input_value: ValueEvent<'a>) -> Self {
        self.data1 = data1;
        self.input_value = input_value;
        self
    }
}

/// builds the event's signal.
pub fn input_event(e: &EventTest<'_>) -> Vec<u8> {
    let mut buffer_data = vec![0_u8; 4096];
    let interface = format!("org.a11y.atspi.Event.{}", e.class_kind);
    let mut data_fields = DataFields::event_signal(
        DirectoryPath::new(e.file_path.as_bytes()).unwrap(),
        &interface,
        e.value_type,
        MethodSignature::new(b"siiva{sv}").unwrap(),
    );
    data_fields.sender = Some(StringValue::of_text(e.bus));
    let mut correspondence =
        WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 7, &data_fields).unwrap();
    let message_body = correspondence.message_body();
    message_body.write_string(e.detail).unwrap();
    message_body.write_i32(e.data1).unwrap();
    message_body.write_i32(0).unwrap();
    match e.input_value {
        ValueEvent::Integer(n) => {
            message_body.open_variant(value_type("i")).unwrap();
            message_body.write_i32(n).unwrap();
        }
        ValueEvent::Natural(n) => {
            message_body.open_variant(value_type("u")).unwrap();
            message_body.write_u32(n).unwrap();
        }
        ValueEvent::TextContent(t) => {
            message_body.open_variant(value_type("s")).unwrap();
            message_body.write_string(t).unwrap();
        }
        ValueEvent::Reference(bus, file_path) => {
            message_body.open_variant(value_type("(so)")).unwrap();
            reference(message_body, bus, file_path);
        }
    }
    message_body.close_variant();
    let listing = message_body.open_list(value_type("(sv)")).unwrap();
    message_body.close_list(listing).unwrap();
    correspondence.complete().unwrap().to_vec()
}
