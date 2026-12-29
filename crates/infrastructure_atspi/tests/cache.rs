//! `Cache.GetItems` and `AddAccessible` with messages built byte by byte.

#![allow(clippy::unwrap_used)]

use infrastructure_atspi::cache::{ElementCache, ErrorCache, FormatCache, ItemsCache};
use infrastructure_dbus::{
    Amount, DataFields, DirectoryPath, ErrorCable, MessageText, MethodSignature, OrderBytes,
    TypeUnique, Writer, WriterMessage,
};

const NEW: &str = "a((so)(so)(so)iiassusau)";
const OLD: &str = "a((so)(so)(so)a(so)assusau)";

fn value_type(spoken_text: &str) -> TypeUnique<'_> {
    TypeUnique::new(spoken_text.as_bytes()).unwrap()
}

fn reference(e: &mut Writer<'_>, object_name: &str, file_path: &str) {
    e.open_structure().unwrap();
    e.write_string(object_name).unwrap();
    e.write_path(DirectoryPath::new(file_path.as_bytes()).unwrap())
        .unwrap();
    e.close_structure();
}

/// a complete element; the old signature carries two children instead of the two integers.
fn element(e: &mut Writer<'_>, object_name: &str, former: bool) {
    e.open_structure().unwrap();
    reference(e, ":1.5", "/obj/uno");
    reference(e, ":1.5", "/raiz");
    reference(e, ":1.5", "/obj/padre");
    if former {
        let mark = e.open_list(value_type("(so)")).unwrap();
        reference(e, ":1.5", "/obj/hijo1");
        reference(e, ":1.5", "/obj/hijo2");
        e.close_list(mark).unwrap();
    } else {
        e.write_i32(3).unwrap();
        e.write_i32(2).unwrap();
    }
    let mark = e.open_list(value_type("s")).unwrap();
    e.write_string("org.a11y.atspi.Accessible").unwrap();
    e.write_string("org.a11y.atspi.Text").unwrap();
    e.close_list(mark).unwrap();
    e.write_string(object_name).unwrap();
    e.write_u32(43).unwrap();
    e.write_string("descripcion").unwrap();
    let mark = e.open_list(value_type("u")).unwrap();
    e.write_u32(0x0000_0480).unwrap();
    e.write_u32(0x0000_0001).unwrap();
    e.close_list(mark).unwrap();
    e.close_structure();
}

fn message_of_items(
    buffer_data: &mut [u8],
    signature: &str,
    former: bool,
    names: &[&str],
) -> usize {
    let data_fields = DataFields::event_signal(
        DirectoryPath::new(b"/org/a11y/atspi/cache").unwrap(),
        "org.a11y.atspi.Cache",
        "GetItems",
        MethodSignature::new(signature.as_bytes()).unwrap(),
    );
    let mut correspondence =
        WriterMessage::event_signal(buffer_data, OrderBytes::Small, 1, &data_fields).unwrap();
    let message_body = correspondence.message_body();
    let mark = message_body.open_list(value_type(&signature[1..])).unwrap();
    for object_name in names {
        element(message_body, object_name, former);
    }
    message_body.close_list(mark).unwrap();
    correspondence.complete().unwrap().len()
}

#[test]
fn reads_new_signature() {
    let mut buffer_data = [0_u8; 2048];
    let length = message_of_items(&mut buffer_data, NEW, false, &["uno", "dos"]);
    let correspondence = MessageText::decode_message(&buffer_data[..length]).unwrap();
    let items = ItemsCache::from_message(&correspondence).unwrap();
    assert_eq!(items.value_format(), FormatCache::Fresh);
    let elements: Vec<_> = items.map(Result::unwrap).collect();
    assert_eq!(elements.len(), 2);
    let first_element = &elements[0];
    assert_eq!(first_element.reference.file_path.spoken_text(), "/obj/uno");
    assert_eq!(
        first_element.parent_node.file_path.spoken_text(),
        "/obj/padre"
    );
    assert_eq!(first_element.index_in_parent, Some(3));
    assert_eq!(first_element.amount_children, 2);
    assert_eq!(first_element.object_name, "uno");
    assert_eq!(first_element.role, 43);
    assert_eq!(first_element.interfaces.clone().count(), 2);
    assert_eq!(elements[1].object_name, "dos");
}

#[test]
fn reads_legacy_qt_signature() {
    let mut buffer_data = [0_u8; 2048];
    let length = message_of_items(&mut buffer_data, OLD, true, &["uno", "dos"]);
    let correspondence = MessageText::decode_message(&buffer_data[..length]).unwrap();
    let items = ItemsCache::from_message(&correspondence).unwrap();
    assert_eq!(items.value_format(), FormatCache::Old);
    let elements: Vec<_> = items.map(Result::unwrap).collect();
    assert_eq!(elements.len(), 2);
    assert_eq!(elements[0].index_in_parent, None);
    assert_eq!(elements[0].amount_children, 2);
    assert_eq!(elements[0].object_name, "uno");
    assert_eq!(elements[0].details, "descripcion");
    let states: Vec<_> = elements[0].states.clone().map(Result::unwrap).collect();
    assert!(matches!(states[0], Amount::U32(0x480)));
    assert!(matches!(states[1], Amount::U32(1)));
}

#[test]
fn both_signatures_produce_the_same_common_result() {
    let mut a = [0_u8; 2048];
    let mut b = [0_u8; 2048];
    let la = message_of_items(&mut a, NEW, false, &["x"]);
    let lb = message_of_items(&mut b, OLD, true, &["x"]);
    let ma = MessageText::decode_message(&a[..la]).unwrap();
    let mb = MessageText::decode_message(&b[..lb]).unwrap();
    let ea: ElementCache<'_> = ItemsCache::from_message(&ma)
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    let eb: ElementCache<'_> = ItemsCache::from_message(&mb)
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    assert_eq!(ea.reference, eb.reference);
    assert_eq!(ea.parent_node, eb.parent_node);
    assert_eq!(ea.object_name, eb.object_name);
    assert_eq!(ea.role, eb.role);
}

#[test]
fn unknown_signature_is_rejected() {
    let mut buffer_data = [0_u8; 256];
    let data_fields = DataFields::event_signal(
        DirectoryPath::new(b"/x").unwrap(),
        "org.a11y.atspi.Cache",
        "GetItems",
        MethodSignature::new(b"as").unwrap(),
    );
    let mut correspondence =
        WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 1, &data_fields).unwrap();
    let mark = correspondence
        .message_body()
        .open_list(value_type("s"))
        .unwrap();
    correspondence.message_body().close_list(mark).unwrap();
    let length = correspondence.complete().unwrap().len();
    let decoded = MessageText::decode_message(&buffer_data[..length]).unwrap();
    assert_eq!(
        ItemsCache::from_message(&decoded).unwrap_err(),
        ErrorCache::SignatureUnknown
    );
}

#[test]
fn truncated_item_returns_error_without_panic() {
    let mut buffer_data = [0_u8; 2048];
    let length = message_of_items(&mut buffer_data, NEW, false, &["uno"]);
    // the body is cut and the declared length is corrected so that the message stays valid
    let cutoff = length - 20;
    let mut project_data = buffer_data[..cutoff].to_vec();
    let body_new = u32::try_from(
        cutoff - (length - u32::from_le_bytes(buffer_data[4..8].try_into().unwrap()) as usize),
    )
    .unwrap();
    project_data[4..8].copy_from_slice(&body_new.to_le_bytes());
    let correspondence = MessageText::decode_message(&project_data).unwrap();
    let outcome = ItemsCache::from_message(&correspondence).and_then(|mut i| i.next().unwrap());
    assert!(outcome.is_err());
}

// With the list cut as much as the body, the error has to come from reading the item itself.
#[test]
fn a_truncated_item_is_an_error_of_the_iterator() {
    let mut buffer_data = [0_u8; 2048];
    let length = message_of_items(&mut buffer_data, NEW, false, &["uno"]);
    let body = u32::from_le_bytes(buffer_data[4..8].try_into().unwrap()) as usize;
    let start = length - body;
    let mut project_data = buffer_data[..length - 20].to_vec();
    project_data[4..8].copy_from_slice(&u32::try_from(body - 20).unwrap().to_le_bytes());
    let list = u32::from_le_bytes(project_data[start..start + 4].try_into().unwrap()) - 20;
    project_data[start..start + 4].copy_from_slice(&list.to_le_bytes());
    let correspondence = MessageText::decode_message(&project_data).unwrap();
    let mut items = ItemsCache::from_message(&correspondence).unwrap();
    assert!(matches!(items.next(), Some(Err(_))));
}

#[test]
fn add_accessible_accepts_both_signatures() {
    for (signature, former) in [(&NEW[1..], false), (&OLD[1..], true)] {
        let mut buffer_data = [0_u8; 1024];
        let data_fields = DataFields::event_signal(
            DirectoryPath::new(b"/org/a11y/atspi/cache").unwrap(),
            "org.a11y.atspi.Cache",
            "AddAccessible",
            MethodSignature::new(signature.as_bytes()).unwrap(),
        );
        let mut correspondence =
            WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 1, &data_fields)
                .unwrap();
        element(correspondence.message_body(), "nuevo", former);
        let length = correspondence.complete().unwrap().len();
        let decoded = MessageText::decode_message(&buffer_data[..length]).unwrap();
        let fetched_value = ElementCache::from_signal(&decoded).unwrap();
        assert_eq!(fetched_value.object_name, "nuevo");
        assert_eq!(fetched_value.index_in_parent.is_some(), !former);
    }
}

#[test]
fn wire_error_is_preserved() {
    let error = ErrorCache::from(ErrorCable::SerialZero);
    assert_eq!(error, ErrorCache::Cable(ErrorCable::SerialZero));
    assert!(error.to_string().contains("serial en cero"));
}

#[test]
fn element_states_form_state_set() {
    let mut buffer_data = [0_u8; 2048];
    let length = message_of_items(&mut buffer_data, NEW, false, &["uno"]);
    let correspondence = MessageText::decode_message(&buffer_data[..length]).unwrap();
    let element = ItemsCache::from_message(&correspondence)
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    assert_eq!(element.set_states().unwrap().bits(), 0x1_0000_0480);
}
