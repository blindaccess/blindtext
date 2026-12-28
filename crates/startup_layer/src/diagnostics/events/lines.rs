//! The line that the monitor prints for each event.

use infrastructure_atspi::input_event::AtspiEvent;
use infrastructure_dbus::Amount;

use crate::diagnostics::text_line::{Data, Format, assemble};
use crate::diagnostics::texts;

use super::value_to_text;

/// event name as `RegisterEvent` requests it: `object:state-changed:focused`.
fn name_event(input_event: &AtspiEvent<'_>) -> String {
    let mut object_name = input_event.class_kind.to_lowercase();
    object_name.push(':');
    for (item_index, letter) in input_event.value_type.chars().enumerate() {
        if letter.is_uppercase() && item_index > 0 {
            object_name.push('-');
        }
        object_name.extend(letter.to_lowercase());
    }
    if !input_event.detail.is_empty() {
        object_name.push(':');
        object_name.push_str(input_event.detail);
    }
    object_name
}

/// short name of a property requested in `RegisterEvent`.
fn name_property(keycode: &str) -> &str {
    match keycode {
        "Name" => "nombre",
        "Description" => "descripcion",
        "Parent" => "padre",
        another_item => another_item,
    }
}

/// the line of an event, in the requested format.
pub(super) fn line_event(value_format: Format, input_event: &AtspiEvent<'_>) -> String {
    // The event monitor has no mirror to establish a public role.
    let redact = matches!(input_event.value_type, "TextChanged" | "Announcement");
    let render = |value: &Amount<'_>| {
        if redact {
            "?".to_owned()
        } else {
            value_to_text(value)
        }
    };
    let mut data_fields: Vec<(&str, Data)> = vec![
        ("evento", name_event(input_event).into()),
        ("objeto", input_event.accessible_object.to_string().into()),
        ("dato1", i64::from(input_event.data1).into()),
        ("dato2", i64::from(input_event.data2).into()),
        (
            "valor",
            render(&Amount::Alternative(input_event.input_value)).into(),
        ),
        ("sistema", input_event.operating_system.into()),
    ];
    let properties: Vec<_> = input_event
        .properties()
        .filter_map(|input_entry| match input_entry {
            Ok((Amount::StringValue(keycode), input_value)) => {
                let name = name_property(keycode.spoken_text().unwrap_or("?"));
                Some((name.to_owned(), render(&input_value)))
            }
            _ => None,
        })
        .collect();
    let quantity = i64::try_from(properties.len()).unwrap_or(i64::MAX);
    data_fields.push(("propiedades", quantity.into()));
    // The application chooses their names, so they do not mix with the fields of the event.
    if !properties.is_empty() {
        data_fields.push(("detalle_propiedades", Data::Pairs(properties)));
    }
    assemble(value_format, texts::TYPE_EVENT, &data_fields)
}
