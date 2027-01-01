//! The line that the monitor prints for each event.

use infrastructure_atspi::atspi_event::AtspiEvent;
use infrastructure_dbus::Amount;

use crate::diagnostics::text_line::{Data, Format, assemble};
use crate::diagnostics::texts;

use super::value_to_text;

/// event name as `RegisterEvent` requests it: `object:state-changed:focused`.
fn name_event(event: &AtspiEvent<'_>) -> String {
    let mut object_name = event.class_kind.to_lowercase();
    object_name.push(':');
    for (item_index, letter) in event.value_type.chars().enumerate() {
        if letter.is_uppercase() && item_index > 0 {
            object_name.push('-');
        }
        object_name.extend(letter.to_lowercase());
    }
    if !event.detail.is_empty() {
        object_name.push(':');
        object_name.push_str(event.detail);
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
pub(super) fn line_event(value_format: Format, event: &AtspiEvent<'_>) -> String {
    // The event monitor has no mirror to establish a public role.
    let redact = matches!(event.value_type, "TextChanged" | "Announcement");
    let render = |value: &Amount<'_>| {
        if redact {
            "?".to_owned()
        } else {
            value_to_text(value)
        }
    };
    let mut data_fields: Vec<(&str, Data)> = vec![
        ("evento", name_event(event).into()),
        ("objeto", event.accessible_object.to_string().into()),
        ("dato1", i64::from(event.data1).into()),
        ("dato2", i64::from(event.data2).into()),
        ("valor", render(&Amount::Alternative(event.value)).into()),
        ("sistema", event.operating_system.into()),
    ];
    let properties: Vec<_> = event
        .properties()
        .filter_map(|input_entry| match input_entry {
            Ok((Amount::StringValue(keycode), content)) => {
                let name = name_property(keycode.text().unwrap_or("?"));
                Some((name.to_owned(), render(&content)))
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
