//! Decoding of the at-spi events, common form `siiva{sv}`.
//!
//! Everything that arrives is untrusted, and this runs for each event: it reserves no memory, does
//! not index, and does not panic. The event borrows its texts from the incoming message.
//!
//! - sender and path of the message form the reference to the object that emitted it, without
//!   querying anything.
//! - the detail may carry the suffix `:system` that gecko adds; it is split off.
//! - the properties the reader asked for in `RegisterEvent` arrive in the dictionary, if the
//!   toolkit sends them.

#![cfg_attr(
    not(test),
    deny(
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects,
        clippy::panic,
        clippy::unreachable
    )
)]

use domain::{ChangeText, ReferenceObject};

use infrastructure_dbus::{
    Alternative, Amount, Dictionary, ErrorCable, MessageText, StringValue, TypeMessage,
};
use thiserror::Error;

/// Common prefix of the event interfaces.
pub const PREFIX_INTERFACE_EVENT: &str = "org.a11y.atspi.Event.";
// The X11 registry emits Modifiers with the historical interface without Event.
pub(crate) const REGISTRY_KEYBOARD: &str = "org.a11y.atspi.Keyboard";
/// Signature of an event body.
pub const SIGNATURE_EVENT: &[u8] = b"siiva{sv}";
/// Suffix that gecko adds to the detail of some events.
pub const SUFFIX_SYSTEM: &str = ":system";

pub(crate) fn changes_geometry_terminal(value_type: &str) -> bool {
    matches!(
        value_type,
        "ColumncountChanged" | "LinecountChanged" | "CharwidthChanged"
    )
}

pub(crate) fn updates_terminal(value_type: &str) -> bool {
    changes_geometry_terminal(value_type)
        || matches!(value_type, "LineChanged" | "ApplicationChanged")
}

/// Why a message could not be read as an event.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum ErrorEvent {
    #[error("el mensaje no es una señal")]
    NoIsSignal,
    #[error("la señal no es de una interfaz de eventos")]
    InterfaceForeign,
    #[error("a la señal le falta {0}")]
    FieldMissing(&'static str),
    #[error("el cuerpo del evento no tiene la firma siiva{{sv}}")]
    SignatureInvalidates,
    #[error(transparent)]
    Cable(#[from] ErrorCable),
}

/// A decoded event. The texts are borrowed from the message.
#[derive(Clone, Debug)]
pub struct AtspiEvent<'a> {
    /// Object that emitted the event.
    pub accessible_object: ReferenceObject<'a>,
    /// Class of the event, the last part of the interface: `Object`, `Window`, `Focus`…
    pub class_kind: &'a str,
    /// Type of the event, the signal member in `CamelCase`: `StateChanged`…
    pub value_type: &'a str,
    /// Event detail without a trailing system marker.
    pub detail: &'a str,
    /// Whether the provider marked this event as a system change.
    pub operating_system: bool,
    /// First datum; in `StateChanged`, 1 if the state was switched on.
    pub data1: i32,
    /// second datum.
    pub data2: i32,
    /// Variant holding the event value, not decoded.
    pub input_value: Alternative<'a>,
    properties: Dictionary<'a>,
}

impl<'a> AtspiEvent<'a> {
    #[must_use]
    pub fn changes_terminal_view(&self) -> bool {
        match self.class_kind {
            "Object" => self.value_type == "TextChanged",
            "Terminal" => updates_terminal(self.value_type),
            _ => false,
        }
    }

    #[must_use]
    pub fn change_text_without_mark_of_system(&self) -> Option<ChangeText> {
        match (
            self.class_kind,
            self.value_type,
            self.detail,
            self.operating_system,
        ) {
            ("Object", "TextChanged", "insert", false) => Some(ChangeText::Insertion),
            ("Object", "TextChanged", "delete", false) => Some(ChangeText::Deletion),
            _ => None,
        }
    }

    /// Whether an object says that it got the focus.
    #[must_use]
    pub fn is_gain_of_focus(&self) -> bool {
        self.class_kind == "Focus"
            || (self.class_kind, self.value_type, self.detail, self.data1)
                == ("Object", "StateChanged", "focused", 1)
    }

    /// The text carried by the event value, if it is a string: the text inserted or deleted by a
    /// `TextChanged`.
    #[must_use]
    pub fn text_of_value(&self) -> Option<&'a str> {
        match self.input_value.input_value().ok()? {
            Amount::StringValue(spoken_text) => spoken_text.spoken_text().ok(),
            _ => None,
        }
    }

    /// Reads a reference to another object when the event includes it.
    #[must_use]
    pub fn reference_of_value(&self) -> Option<ReferenceObject<'a>> {
        let (sender, path) = crate::batch::reference(self.input_value.input_value().ok()?)?;
        Some(ReferenceObject { sender, path })
    }

    /// Walks the properties the toolkit sent within the event, without reserving memory. An empty
    /// list means the toolkit does not send them.
    #[must_use]
    pub fn properties(&self) -> Dictionary<'a> {
        self.properties.clone()
    }

    /// Looks up a property by name, for example `accessible-name`.
    ///
    /// # Errors
    /// The dictionary is malformed before finding it.
    pub fn property(&self, object_name: &str) -> Result<Option<Amount<'a>>, ErrorCable> {
        for input_entry in self.properties() {
            let (keycode, input_value) = input_entry?;
            let Amount::StringValue(keycode) = keycode else {
                continue;
            };
            if keycode.bytes() != object_name.as_bytes() {
                continue;
            }
            return Ok(match input_value {
                Amount::Alternative(variant) => Some(variant.input_value()?),
                other_item => Some(other_item),
            });
        }
        Ok(None)
    }
}

/// Recognize both the Gecko spelling and the AT-SPI wire spelling.
#[must_use]
pub fn separate_suffix_system(detail: &str) -> (&str, bool) {
    match detail
        .strip_suffix(SUFFIX_SYSTEM)
        .or_else(|| detail.strip_suffix("/system"))
    {
        Some(clean) => (clean, true),
        None => (detail, false),
    }
}

// Recognizes the name of the XML and the interface used by the Debian registry.
fn event_class<'a>(interface: &'a str, member: &str) -> Option<&'a str> {
    if interface == REGISTRY_KEYBOARD && member == "Modifiers" {
        return Some("Keyboard");
    }
    interface.strip_prefix(PREFIX_INTERFACE_EVENT)
}

/// Decodes an event signal. It only validates what it reads: the value and the properties are left
/// unvisited until requested.
///
/// # Errors
/// The message is not a signal of `org.a11y.atspi.Event.*`, it lacks sender, path or member, the
/// signature is not `siiva{sv}`, or the body is malformed.
pub fn decode_event<'a>(correspondence: &MessageText<'a>) -> Result<AtspiEvent<'a>, ErrorEvent> {
    let masthead = correspondence.masthead();
    if masthead.fixed.value_type != TypeMessage::Signal {
        return Err(ErrorEvent::NoIsSignal);
    }
    let data_fields = &masthead.data_fields;
    let interface = present(data_fields.interface, "la interfaz")?;
    let value_type = present(data_fields.member, "el miembro")?;
    let class_kind = event_class(interface, value_type).ok_or(ErrorEvent::InterfaceForeign)?;
    let sender = present(data_fields.sender, "el remitente")?;
    let path = data_fields
        .file_path
        .ok_or(ErrorEvent::FieldMissing("la ruta"))?
        .spoken_text();
    if data_fields.signature_body().bytes() != SIGNATURE_EVENT {
        return Err(ErrorEvent::SignatureInvalidates);
    }
    let Body {
        detail,
        data1,
        data2,
        input_value,
        properties,
    } = Body::read_from(correspondence)?;
    let (detail, operating_system) = separate_suffix_system(detail.spoken_text()?);
    Ok(AtspiEvent {
        accessible_object: ReferenceObject { sender, path },
        class_kind,
        value_type,
        detail,
        operating_system,
        data1,
        data2,
        input_value,
        properties,
    })
}

/// The text of a header field that an event has to carry.
fn present<'a>(field: Option<StringValue<'a>>, name: &'static str) -> Result<&'a str, ErrorEvent> {
    Ok(field.ok_or(ErrorEvent::FieldMissing(name))?.spoken_text()?)
}

/// The five values of the body of an event.
struct Body<'a> {
    detail: StringValue<'a>,
    data1: i32,
    data2: i32,
    input_value: Alternative<'a>,
    properties: Dictionary<'a>,
}

impl<'a> Body<'a> {
    fn read_from(correspondence: &MessageText<'a>) -> Result<Self, ErrorEvent> {
        let mut input_values = correspondence.input_values();
        let mut next = || following(&mut input_values);
        let (
            Some(Amount::StringValue(detail)),
            Some(Amount::I32(data1)),
            Some(Amount::I32(data2)),
            Some(Amount::Alternative(input_value)),
            Some(Amount::Dictionary(properties)),
        ) = (next()?, next()?, next()?, next()?, next()?)
        else {
            return Err(ErrorEvent::SignatureInvalidates);
        };
        Ok(Self {
            detail,
            data1,
            data2,
            input_value,
            properties,
        })
    }
}

fn following<'a>(
    input_values: &mut infrastructure_dbus::Values<'a>,
) -> Result<Option<Amount<'a>>, ErrorCable> {
    input_values.next().transpose()
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::tests_common::input_event;

    // Leave near matches and internal markers intact.
    #[test]
    fn system_suffix_is_split_only_at_end() {
        assert_eq!(separate_suffix_system("focused:system"), ("focused", true));
        assert_eq!(separate_suffix_system("insert/system"), ("insert", true));
        assert_eq!(separate_suffix_system("delete/system"), ("delete", true));
        assert_eq!(separate_suffix_system("a/system/b"), ("a/system/b", false));
        assert_eq!(separate_suffix_system("focused"), ("focused", false));
        assert_eq!(separate_suffix_system(":system"), ("", true));
        assert_eq!(separate_suffix_system(":systems"), (":systems", false));
        assert_eq!(separate_suffix_system("a:system:b"), ("a:system:b", false));
    }

    #[test]
    fn classifies_text_changes_only_without_system_marker() {
        let cases = [
            (
                "Object",
                "TextChanged",
                "insert",
                Some(ChangeText::Insertion),
            ),
            (
                "Object",
                "TextChanged",
                "delete",
                Some(ChangeText::Deletion),
            ),
            ("Object", "TextChanged", "insert/system", None),
            ("Object", "TextChanged", "delete/system", None),
            ("Object", "TextChanged", "insert:system", None),
            ("Object", "TextChanged", "delete:system", None),
            ("Object", "TextChanged", "insert:systems", None),
            ("Object", "TextCaretMoved", "insert", None),
            ("Window", "TextChanged", "insert", None),
        ];
        for (class_kind, value_type, detail, anticipated) in cases {
            let bytes = input_event(
                [class_kind, value_type],
                [":1.7", "/campo"],
                detail,
                0,
                None,
            );
            let correspondence = MessageText::decode_message(&bytes).unwrap();
            let input_event = decode_event(&correspondence).unwrap();
            assert_eq!(
                input_event.change_text_without_mark_of_system(),
                anticipated,
                "{detail}"
            );
        }
    }
}
