//! Writing and reading any value, in both byte orders, with random signatures within the caps.

mod common;

use common::generators::{
    Data, Kind, author, coincides, data_deep, data_record, depth, fits_signature, signature_of,
    type_deep, value_type,
};
use common::{response_get_items, signal_state_changed};
use infrastructure_dbus::{
    DataFields, DirectoryPath, ErrorCable, Flags, MessageText, MethodSignature, OrderBytes,
    TypeMessage, TypeUnique, WriterMessage,
};
use proptest::prelude::*;

const COMMANDS: [OrderBytes; 2] = [OrderBytes::Small, OrderBytes::Large];

/// Writes `project_data` as the body of a signal.
fn assemble_message<'a>(
    buffer_data: &'a mut [u8],
    order: OrderBytes,
    signature: &str,
    project_data: &[Data],
) -> Result<&'a [u8], ErrorCable> {
    let data_fields = DataFields::event_signal(
        DirectoryPath::new(b"/org/a11y/atspi/accessible/2")?,
        "org.a11y.atspi.Event.Object",
        "StateChanged",
        MethodSignature::new(signature.as_bytes())?,
    );
    let mut correspondence = WriterMessage::event_signal(buffer_data, order, 1, &data_fields)?;
    for data_record in project_data {
        author(data_record, correspondence.message_body())?;
    }
    correspondence.complete()
}

fn failure(error: ErrorCable) -> TestCaseError {
    TestCaseError::fail(error.to_string())
}

/// Checks that what was written reads back the same, and that skipping lands at the same place.
fn inspect_state(signature: &str, project_data: &[Data]) -> Result<(), TestCaseError> {
    let mut buffer_data = vec![0_u8; 1 << 20];
    for order in COMMANDS {
        let bytes =
            assemble_message(&mut buffer_data, order, signature, project_data).map_err(failure)?;
        let correspondence = MessageText::decode_message(bytes).map_err(failure)?;
        prop_assert_eq!(correspondence.masthead().fixed.long_total, bytes.len());
        prop_assert_eq!(
            correspondence
                .masthead()
                .data_fields
                .signature_body()
                .spoken_text(),
            signature
        );

        let mut input_values = correspondence.input_values();
        for anticipated in project_data {
            let Some(fetched_value) = input_values.next() else {
                return Err(TestCaseError::fail("faltan valores"));
            };
            let fetched_value = fetched_value.map_err(failure)?;
            prop_assert!(
                coincides(anticipated, fetched_value),
                "no coincide: {:?}",
                anticipated
            );
        }
        prop_assert!(input_values.next().is_none());

        let mut message_body = correspondence.message_body();
        let signature_body = correspondence.masthead().data_fields.signature_body();
        message_body
            .skip_signature(signature_body)
            .map_err(failure)?;
        prop_assert_eq!(message_body.remaining(), 0);

        // Skipping and reading advance the same way, value by value.
        let mut per_jump = correspondence.message_body();
        let mut per_reading = correspondence.message_body();
        for type_value in signature_body.types() {
            per_jump.bypass(type_value).map_err(failure)?;
            per_reading.fetch_value(type_value).map_err(failure)?;
            prop_assert_eq!(per_jump.item_position(), per_reading.item_position());
        }
    }
    Ok(())
}

/// List of types with its signature and values.
fn body_to_the_random() -> impl Strategy<Value = (String, Vec<Data>)> {
    prop::collection::vec(value_type(), 0..6)
        .prop_filter("firma corta", |types| signature_of(types).len() <= 255)
        .prop_flat_map(|types| {
            let signature = signature_of(&types);
            let project_data: Vec<_> = types.into_iter().map(data_record).collect();
            (Just(signature), project_data)
        })
        .prop_filter("dentro del tope de profundidad", |(_, project_data)| {
            project_data
                .iter()
                .all(|data_record| depth(data_record) <= 64)
        })
}

fn body_deep() -> impl Strategy<Value = (String, Data)> {
    type_deep()
        .prop_filter("firma corta", |value_type: &Kind| {
            value_type.signature_text().len() <= 255
        })
        .prop_flat_map(|value_type| (Just(value_type.signature_text()), data_deep(&value_type)))
        .prop_filter("dentro del tope de profundidad", |(_, data_record)| {
            depth(data_record) <= 64
        })
}

// Four levels of structures of four bytes each: the depth is allowed and the signature is not.
#[test]
fn a_type_that_does_not_fit_in_a_signature_is_not_a_variant_content() {
    let mut tree = Kind::Byte;
    for _ in 0..4 {
        tree = Kind::Structure(vec![tree; 4]);
    }
    assert_eq!(tree.signature_text().len(), 256 + 170);
    assert!(!fits_signature(&tree));
    // 253 bytes and their two parentheses
    let longest = Kind::Structure(vec![Kind::Byte; 253]);
    assert_eq!(longest.signature_text().len(), 255);
    assert!(fits_signature(&longest));
    let value = Data::Structure(vec![Data::Byte(1); 253]);
    let variant = Data::Alternative(longest, Box::new(value));
    inspect_state("v", core::slice::from_ref(&variant)).unwrap();
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn any_body_round_trip_and_turn((signature, project_data) in body_to_the_random()) {
        inspect_state(&signature, &project_data)?;
    }

    #[test]
    fn bodies_in_the_limits_of_depth_round_trip_and_turn((signature, data_record) in body_deep()) {
        inspect_state(&signature, core::slice::from_ref(&data_record))?;
    }

    #[test]
    fn a_generated_message_that_is_corrupt_never_breaks(
        (signature, project_data) in body_to_the_random(),
        item_position in any::<prop::sample::Index>(),
        input_value in any::<u8>(),
    ) {
        let mut buffer_data = vec![0_u8; 1 << 20];
        for order in COMMANDS {
            let length = assemble_message(&mut buffer_data, order, &signature, &project_data).map_err(failure)?.len();
            let mut corrupt = buffer_data[..length].to_vec();
            corrupt[item_position.index(length)] = input_value;
            if let Ok(correspondence) = MessageText::decode_message(&corrupt) {
                for fetched_value in correspondence.input_values() {
                    if let Ok(fetched_value) = fetched_value {
                        let _ = common::traversal::traverse(fetched_value);
                    } else {
                        break;
                    }
                }
            }
        }
    }
}

#[test]
fn exact_depth_64_round_trips() {
    // 32 lists and 32 structures with an integer at the bottom.
    let mut project_data = Data::I32(5);
    let mut type_current = Kind::I32;
    for _ in 0..32 {
        type_current = Kind::Structure(vec![type_current]);
        project_data = Data::Structure(vec![project_data]);
    }
    for _ in 0..32 {
        let element = type_current.clone();
        type_current = Kind::List(Box::new(element.clone()));
        project_data = Data::List(element, vec![project_data]);
    }
    inspect_state(&type_current.signature_text(), &[project_data]).unwrap();
}

/// Rewrites the two messages built by hand with the crate's writer: they must come out identical.
#[test]
fn written_state_changed_matches_manually_built_message() {
    for order in COMMANDS {
        let mut buffer_data = [0xee_u8; 512];
        let data_fields = DataFields {
            sender: Some(infrastructure_dbus::StringValue::of_text(":1.42")),
            ..DataFields::event_signal(
                DirectoryPath::new(common::PATH_OBJECT.as_bytes()).unwrap(),
                "org.a11y.atspi.Event.Object",
                "StateChanged",
                MethodSignature::new(common::SIGNATURE_EVENT).unwrap(),
            )
        };
        let mut correspondence = WriterMessage::new(
            &mut buffer_data,
            order,
            (TypeMessage::Signal, Flags::WITHOUT_RESPONSE),
            77,
            &data_fields,
        )
        .unwrap();
        let message_body = correspondence.message_body();
        message_body.write_string("focused").unwrap();
        message_body.write_i32(1).unwrap();
        message_body.write_i32(0).unwrap();
        message_body
            .open_variant(TypeUnique::new(b"i").unwrap())
            .unwrap();
        message_body.write_i32(0).unwrap();
        message_body.close_variant();
        let dictionary = TypeUnique::new(b"a{sv}").unwrap();
        let listing = message_body
            .open_list(dictionary.element().unwrap())
            .unwrap();
        message_body.open_structure().unwrap();
        message_body.write_string("accessible-name").unwrap();
        message_body
            .open_variant(TypeUnique::new(b"s").unwrap())
            .unwrap();
        message_body.write_string("Aceptar").unwrap();
        message_body.close_variant();
        message_body.close_structure();
        message_body.open_structure().unwrap();
        message_body.write_string("accessible-role").unwrap();
        message_body
            .open_variant(TypeUnique::new(b"u").unwrap())
            .unwrap();
        message_body.write_u32(43).unwrap();
        message_body.close_variant();
        message_body.close_structure();
        message_body.close_list(listing).unwrap();
        assert_eq!(
            correspondence.complete().unwrap(),
            signal_state_changed(order)
        );
    }
}

/// Writes a `(so)` reference.
fn reference(
    message_body: &mut infrastructure_dbus::Writer<'_>,
    object_name: &str,
    file_path: &str,
) -> Result<(), ErrorCable> {
    message_body.open_structure()?;
    message_body.write_string(object_name)?;
    message_body.write_path(DirectoryPath::new(file_path.as_bytes())?)?;
    message_body.close_structure();
    Ok(())
}

/// Writes a `Cache.GetItems` node.
fn node(
    message_body: &mut infrastructure_dbus::Writer<'_>,
    routes: [&str; 3],
    numbers: [i32; 2],
    interfaces: &[&str],
    texts: (&str, u32, &str),
    states: &[u32],
) -> Result<(), ErrorCable> {
    message_body.open_structure()?;
    for file_path in routes {
        reference(message_body, common::SENDER, file_path)?;
    }
    message_body.write_i32(numbers[0])?;
    message_body.write_i32(numbers[1])?;
    let listing = message_body.open_list(TypeUnique::new(b"s")?)?;
    for interface in interfaces {
        message_body.write_string(interface)?;
    }
    message_body.close_list(listing)?;
    message_body.write_string(texts.0)?;
    message_body.write_u32(texts.1)?;
    message_body.write_string(texts.2)?;
    let listing = message_body.open_list(TypeUnique::new(b"u")?)?;
    for current_status in states {
        message_body.write_u32(*current_status)?;
    }
    message_body.close_list(listing)?;
    message_body.close_structure();
    Ok(())
}

#[test]
fn written_get_items_matches_hand_built_message() {
    use infrastructure_dbus::StringValue;
    for order in COMMANDS {
        let mut buffer_data = [0xee_u8; 1024];
        let data_fields = DataFields {
            serial_response: Some(7),
            destination: Some(StringValue::of_text(":1.7")),
            sender: Some(StringValue::of_text(common::SENDER)),
            signature: Some(MethodSignature::new(common::SIGNATURE_GET_ITEMS).unwrap()),
            ..DataFields::default()
        };
        let mut correspondence = WriterMessage::new(
            &mut buffer_data,
            order,
            (TypeMessage::ReturnMethod, Flags::WITHOUT_RESPONSE),
            78,
            &data_fields,
        )
        .unwrap();
        let message_body = correspondence.message_body();
        let element = MethodSignature::new(common::SIGNATURE_GET_ITEMS)
            .unwrap()
            .types()
            .next()
            .and_then(TypeUnique::element)
            .unwrap();
        let listing = message_body.open_list(element).unwrap();
        node(
            message_body,
            [common::PATH_OBJECT, common::PATH_ROOT, common::PATH_PARENT],
            [0, 3],
            &["org.a11y.atspi.Accessible", "org.a11y.atspi.Action"],
            ("Aceptar", 43, ""),
            &[0x100, 0x2],
        )
        .unwrap();
        node(
            message_body,
            [common::PATH_CHILD, common::PATH_ROOT, common::PATH_OBJECT],
            [1, 0],
            &[],
            ("", 7, "Botón"),
            &[],
        )
        .unwrap();
        message_body.close_list(listing).unwrap();
        assert_eq!(
            correspondence.complete().unwrap(),
            response_get_items(order)
        );
    }
}
