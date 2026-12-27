use std::hash::{DefaultHasher, Hash, Hasher};

use infrastructure_dbus::{Amount, MessageText, Values};

use crate::batch::reference;

const SIGNATURE: &[u8] = b"a((so)i(so)ib)";
const MAXIMUM_RANGES: usize = 32;
const OBJECT_NULL: &str = "/org/a11y/atspi/null";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionDocument {
    WithoutCrossing,
    BetweenObjects { quantity: u32, signature: u64 },
}

impl SelectionDocument {
    #[must_use]
    pub const fn quantity(self) -> u32 {
        match self {
            Self::WithoutCrossing => 0,
            Self::BetweenObjects { quantity, .. } => quantity,
        }
    }
}

pub(super) fn read_selection_document(
    correspondence: &MessageText<'_>,
    bus: &str,
) -> Option<SelectionDocument> {
    if correspondence
        .masthead()
        .data_fields
        .signature_body()
        .bytes()
        != SIGNATURE
    {
        return None;
    }
    let Amount::List(ranges) = correspondence.input_values().next()?.ok()? else {
        return None;
    };
    let mut quantity = 0;
    let mut signature = DefaultHasher::new();
    for (item_index, range_extent) in ranges.enumerate() {
        if item_index >= MAXIMUM_RANGES {
            return None;
        }
        let range_extent = read_range(range_extent.ok()?, bus)?;
        if range_extent.0.file_path != range_extent.1.file_path {
            quantity += 1;
            range_extent.hash(&mut signature);
        }
    }
    Some(if quantity == 0 {
        SelectionDocument::WithoutCrossing
    } else {
        SelectionDocument::BetweenObjects {
            quantity,
            signature: signature.finish(),
        }
    })
}

#[derive(Hash)]
struct Extreme<'a> {
    file_path: &'a str,
    item_position: u32,
}

fn read_range<'a>(input_value: Amount<'a>, bus: &str) -> Option<(Extreme<'a>, Extreme<'a>)> {
    let Amount::Structure(mut data_fields) = input_value else {
        return None;
    };
    let startup_state = extreme(&mut data_fields, bus)?;
    let end_point = extreme(&mut data_fields, bus)?;
    let Amount::Boolean(_) = data_fields.next()?.ok()? else {
        return None;
    };
    Some((startup_state, end_point))
}

fn extreme<'a>(data_fields: &mut Values<'a>, bus: &str) -> Option<Extreme<'a>> {
    let (emitter, file_path) = reference(data_fields.next()?.ok()?)?;
    let Amount::I32(item_position) = data_fields.next()?.ok()? else {
        return None;
    };
    if bus.is_empty() || emitter != bus || file_path == OBJECT_NULL {
        return None;
    }
    Some(Extreme {
        file_path,
        item_position: u32::try_from(item_position).ok()?,
    })
}

#[cfg(test)]
mod test_suite {
    use infrastructure_dbus::{
        DataFields, DirectoryPath, Flags, MethodSignature, OrderBytes, TypeMessage, TypeUnique,
        WriterMessage,
    };

    use super::*;

    const BUS: &str = ":1.20";
    type Extreme<'a> = (&'a str, &'a str, i32);
    type ValueRange<'a> = (Extreme<'a>, Extreme<'a>, bool);

    fn read_from(ranges: &[ValueRange<'_>]) -> Option<SelectionDocument> {
        let data_fields = DataFields {
            serial_response: Some(1),
            signature: Some(MethodSignature::new_instance(SIGNATURE).unwrap()),
            ..DataFields::default()
        };
        let mut bytes = [0; 4096];
        let mut output_writer = WriterMessage::new_item(
            &mut bytes,
            OrderBytes::Small,
            TypeMessage::ReturnMethod,
            Flags::default(),
            1,
            &data_fields,
        )
        .unwrap();
        let message_body = output_writer.message_body();
        let listing = message_body
            .open_list(TypeUnique::new_item(b"((so)i(so)ib)").unwrap())
            .unwrap();
        for &(startup_state, end_point, active_state) in ranges {
            message_body.open_structure().unwrap();
            for (bus, file_path, item_position) in [startup_state, end_point] {
                message_body.open_structure().unwrap();
                message_body.write_string(bus).unwrap();
                message_body
                    .write_path(DirectoryPath::new_instance(file_path.as_bytes()).unwrap())
                    .unwrap();
                message_body.close_structure();
                message_body.write_i32(item_position).unwrap();
            }
            message_body.write_boolean(active_state).unwrap();
            message_body.close_structure();
        }
        message_body.close_list(listing).unwrap();
        let correspondence =
            MessageText::decode_message(output_writer.complete().unwrap()).unwrap();
        read_selection_document(&correspondence, BUS)
    }

    #[test]
    fn recognizes_ranges_between_objects_and_endpoint_changes() {
        let first_element = (BUS, "/primero", 1);
        let second_item = (BUS, "/segundo", 4);
        let base = read_from(&[(first_element, second_item, false)]).unwrap();
        assert_eq!(base.quantity(), 1);
        assert_eq!(read_from(&[(first_element, second_item, true)]), Some(base));
        assert_ne!(
            read_from(&[(first_element, (BUS, "/segundo", 5), false)]),
            Some(base)
        );
        assert_eq!(
            read_from(&[
                (first_element, second_item, false),
                (second_item, (BUS, "/tercero", 2), false)
            ])
            .unwrap()
            .quantity(),
            2
        );
    }

    #[test]
    fn distinguishes_unselected_objects_in_an_invalid_reply() {
        let first_element = (BUS, "/primero", 0);
        assert_eq!(read_from(&[]), Some(SelectionDocument::WithoutCrossing));
        assert_eq!(
            read_from(&[(first_element, (BUS, "/primero", 4), false)]),
            Some(SelectionDocument::WithoutCrossing)
        );
        for end_point in [
            (BUS, OBJECT_NULL, 0),
            (":1.21", "/otro", 4),
            (BUS, "/segundo", -1),
        ] {
            assert_eq!(read_from(&[(first_element, end_point, false)]), None);
        }
        assert_eq!(
            read_from(&[(first_element, (BUS, "/segundo", 1), false); MAXIMUM_RANGES + 1]),
            None
        );
    }
}
