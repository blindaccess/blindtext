//! variants with unexpected types: they are discarded without failing.

#![allow(clippy::unwrap_used)]

use infrastructure_atspi::variants::{DataVariant, PropertiesEvent, classify};
use infrastructure_dbus::{DirectoryPath, ErrorCable, OrderBytes, Reader, TypeUnique, Writer};

fn value_type(spoken_text: &str) -> TypeUnique<'_> {
    TypeUnique::new_item(spoken_text.as_bytes()).unwrap()
}

fn classify_bytes(bytes: &[u8]) -> Result<DataVariant<'_>, ErrorCable> {
    let mut reader = Reader::new_item(bytes, OrderBytes::Small);
    let variant = reader.read_variant()?;
    classify(&variant)
}

#[test]
fn recognizes_text_integers_and_booleans() {
    let mut buffer_data = [0_u8; 64];
    let mut e = Writer::new_item(&mut buffer_data, OrderBytes::Small);
    e.open_variant(value_type("s")).unwrap();
    e.write_string("hola").unwrap();
    e.close_variant();
    assert_eq!(
        classify_bytes(e.written()).unwrap(),
        DataVariant::TextContent("hola")
    );

    let mut buffer_data = [0_u8; 64];
    let mut e = Writer::new_item(&mut buffer_data, OrderBytes::Small);
    e.open_variant(value_type("i")).unwrap();
    e.write_i32(-4).unwrap();
    e.close_variant();
    assert_eq!(
        classify_bytes(e.written()).unwrap(),
        DataVariant::Integer(-4)
    );

    let mut buffer_data = [0_u8; 64];
    let mut e = Writer::new_item(&mut buffer_data, OrderBytes::Small);
    e.open_variant(value_type("b")).unwrap();
    e.write_boolean(true).unwrap();
    e.close_variant();
    assert_eq!(
        classify_bytes(e.written()).unwrap(),
        DataVariant::Boolean(true)
    );
}

#[test]
fn recognizes_only_one_reference() {
    let mut buffer_data = [0_u8; 128];
    let mut e = Writer::new_item(&mut buffer_data, OrderBytes::Small);
    e.open_variant(value_type("(so)")).unwrap();
    e.open_structure().unwrap();
    e.write_string(":1.9").unwrap();
    e.write_path(DirectoryPath::new_instance(b"/a/b").unwrap())
        .unwrap();
    e.close_structure();
    e.close_variant();
    match classify_bytes(e.written()).unwrap() {
        DataVariant::Reference(r) => {
            assert_eq!(r.name_bus, ":1.9");
            assert_eq!(r.file_path.spoken_text(), "/a/b");
        }
        other_item => panic!("{other_item:?}"),
    }
}

#[test]
fn unexpected_types_are_discarded() {
    // doble
    let mut buffer_data = [0_u8; 64];
    let mut e = Writer::new_item(&mut buffer_data, OrderBytes::Small);
    e.open_variant(value_type("d")).unwrap();
    e.write_double(1.5).unwrap();
    e.close_variant();
    assert_eq!(classify_bytes(e.written()).unwrap(), DataVariant::Discarded);
    // list of integers
    let mut buffer_data = [0_u8; 64];
    let mut e = Writer::new_item(&mut buffer_data, OrderBytes::Small);
    e.open_variant(value_type("ai")).unwrap();
    let mark = e.open_list(value_type("i")).unwrap();
    e.write_i32(1).unwrap();
    e.close_list(mark).unwrap();
    e.close_variant();
    assert_eq!(classify_bytes(e.written()).unwrap(), DataVariant::Discarded);
    // structure that is not a reference
    let mut buffer_data = [0_u8; 64];
    let mut e = Writer::new_item(&mut buffer_data, OrderBytes::Small);
    e.open_variant(value_type("(ii)")).unwrap();
    e.open_structure().unwrap();
    e.write_i32(1).unwrap();
    e.write_i32(2).unwrap();
    e.close_structure();
    e.close_variant();
    assert_eq!(classify_bytes(e.written()).unwrap(), DataVariant::Discarded);
}

#[test]
fn truncated_variant_returns_error_without_panic() {
    // says it carries an integer but bytes are missing
    assert!(classify_bytes(&[1, b'i', 0, 1]).is_err());
    // signature with garbage
    assert!(classify_bytes(&[1, b'!', 0]).is_err());
}

#[test]
fn dictionary_mixes_types_and_preserves_known_entries() {
    let mut buffer_data = [0_u8; 256];
    let mut e = Writer::new_item(&mut buffer_data, OrderBytes::Small);
    let mark = e.open_list(value_type("a{sv}").element().unwrap()).unwrap();
    for (keycode, signature) in [("nombre", "s"), ("peso", "d"), ("cantidad", "u")] {
        e.open_structure().unwrap();
        e.write_string(keycode).unwrap();
        e.open_variant(value_type(signature)).unwrap();
        match signature {
            "s" => e.write_string("caja").unwrap(),
            "d" => e.write_double(2.0).unwrap(),
            _ => e.write_u32(9).unwrap(),
        }
        e.close_variant();
        e.close_structure();
    }
    e.close_list(mark).unwrap();
    let mut reader = Reader::new_item(e.written(), OrderBytes::Small);
    let dictionary = reader.read_dictionary(value_type("a{sv}")).unwrap();
    let project_data: Vec<_> = PropertiesEvent::new_item(dictionary)
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        project_data,
        [
            ("nombre", DataVariant::TextContent("caja")),
            ("peso", DataVariant::Discarded),
            ("cantidad", DataVariant::Natural(9)),
        ]
    );
}
