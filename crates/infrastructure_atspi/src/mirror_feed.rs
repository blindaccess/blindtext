//! Translates the messages of the applications into the changes and the cards of the mirror.

use accessible_mirror::{
    Change, ChangeNotice, Effect, ErrorMirror, Mirror, ObjectCard, ObjectText,
    interfaces::Interfaces, option_flags,
};
use domain::{ReferenceObject, State};
use infrastructure_dbus::{Amount, MessageText};

use crate::cache::{ElementCache, ErrorCache, ItemsCache, reference_from_signal};
use crate::event_filter::registry_input;
use crate::input_event::{
    AtspiEvent, PREFIX_INTERFACE_EVENT, changes_geometry_terminal, decode_event,
};
use crate::interface_names::interface_named;
use crate::property_table::field_table;
use crate::states::value_of_detail;

/// Interface of the cache signals.
const INTERFACE_CACHE: &str = "org.a11y.atspi.Cache";

/// What happened when loading a `GetItems` reply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SummaryLoad {
    /// stored objects.
    pub imported: usize,
    /// Objects of another bus name, which are not stored in this application's table.
    pub foreign: usize,
    /// Elements that could not be read or stored.
    pub malformed_state: usize,
    /// The read was cut off by a malformed body.
    pub cut_operation: bool,
}

/// Keeps the mirror up to date with the messages of the applications.
pub trait MirrorFeed {
    /// Applies a signal: the cache signals and the object and window events. Any other is ignored.
    fn apply_message(&mut self, message: &MessageText<'_>) -> Effect;

    /// Applies an `Object` or `Window` event to the mirror.
    fn apply_event(&mut self, event: &AtspiEvent<'_>) -> Effect;

    /// Loads a whole `GetItems` reply from application `bus`. Objects of another bus name are
    /// counted and skipped.
    ///
    /// # Errors
    /// The application is not registered.
    fn load_items(&mut self, bus: &str, items: ItemsCache<'_>) -> Result<SummaryLoad, ErrorMirror>;
}

impl MirrorFeed for Mirror {
    fn apply_message(&mut self, message: &MessageText<'_>) -> Effect {
        let fields = message.masthead().data_fields;
        let interface = fields.interface.and_then(|name| name.spoken_text().ok());
        let Some(interface) = interface else {
            return Effect::Ignored;
        };
        // Registry events do not modify the tree of an application.
        if interface.starts_with(PREFIX_INTERFACE_EVENT) && !registry_input(interface) {
            return match decode_event(message) {
                Ok(event) => self.apply_event(&event),
                Err(_) => Effect::Ignored,
            };
        }
        if interface != INTERFACE_CACHE {
            return Effect::Ignored;
        }
        match fields.member.and_then(|member| member.spoken_text().ok()) {
            Some("AddAccessible") => add_from_signal(self, message),
            Some("RemoveAccessible") => remove_from_signal(self, message),
            Some("Ready") => Effect::CacheList,
            _ => Effect::Ignored,
        }
    }

    fn apply_event(&mut self, event: &AtspiEvent<'_>) -> Effect {
        let object = event.accessible_object;
        if let Some(change) = change_of(event) {
            return self.apply(&ChangeNotice { object, change });
        }
        if self.application_layer(object.sender).is_none() {
            return Effect::ApplicationUnknown;
        }
        Effect::Ignored
    }

    fn load_items(&mut self, bus: &str, items: ItemsCache<'_>) -> Result<SummaryLoad, ErrorMirror> {
        self.application_layer(bus)
            .ok_or(ErrorMirror::ApplicationUnknown)?;
        let mut summary = SummaryLoad::default();
        for element in items {
            match element {
                Ok(element) if element.reference.name_bus != bus => summary.foreign += 1,
                Ok(element) => match self.add_card(&card_of(&element)) {
                    Ok(_) => summary.imported += 1,
                    Err(_) => summary.malformed_state += 1,
                },
                Err(ErrorCache::Cable(_)) => {
                    summary.cut_operation = true;
                    break;
                }
                Err(_) => summary.malformed_state += 1,
            }
        }
        Ok(summary)
    }
}

// Tell whether a signal talks about its sender. A direct connection does not name it.
fn is_own(message: &MessageText<'_>, bus: &str) -> bool {
    let sender = message.masthead().data_fields.sender;
    sender.is_none_or(|sender| sender.spoken_text().is_ok_and(|sender| sender == bus))
}

// Add the object of a signal, which has to belong to the application that sends it.
fn add_from_signal(mirror: &mut Mirror, message: &MessageText<'_>) -> Effect {
    match ElementCache::from_signal(message) {
        Ok(element) if is_own(message, element.reference.name_bus) => {
            mirror.add_new_card(&card_of(&element))
        }
        _ => Effect::Ignored,
    }
}

// Remove the object of a signal, under the same condition.
fn remove_from_signal(mirror: &mut Mirror, message: &MessageText<'_>) -> Effect {
    let Ok(reference) = reference_from_signal(message) else {
        return Effect::Ignored;
    };
    if !is_own(message, reference.name_bus) {
        return Effect::Ignored;
    }
    mirror
        .remove_object(reference.name_bus, reference.file_path.spoken_text())
        .map_or(Effect::ObjectUnknown, Effect::DestroyedObject)
}

// Read the card that the cache gives of an object.
fn card_of<'a>(element: &ElementCache<'a>) -> ObjectCard<'a> {
    let mut interfaces = Interfaces::default();
    for interface in element.interfaces.clone() {
        if let Ok(Amount::StringValue(name)) = interface
            && let Ok(name) = name.spoken_text()
            && let Some(interface) = interface_named(name)
        {
            interfaces.add(interface);
        }
    }
    let address = |reference: &crate::cache::ReferenceObject<'a>| ReferenceObject {
        sender: reference.name_bus,
        file_path: reference.file_path.spoken_text(),
    };
    ObjectCard {
        object: address(&element.reference),
        parent: address(&element.parent_node),
        index: element.index_in_parent,
        children: element.amount_children,
        interfaces,
        name: element.object_name,
        description: element.details,
        role: element.role,
        states: element.set_states().ok(),
    }
}

/// The `(so)` reference of a value already read.
pub(crate) fn reference_in_value(value: Amount<'_>) -> Option<(&str, &str)> {
    let Amount::Structure(mut fields) = value else {
        return None;
    };
    let Amount::StringValue(bus) = fields.next()?.ok()? else {
        return None;
    };
    let Amount::DirectoryPath(path) = fields.next()?.ok()? else {
        return None;
    };
    Some((bus.spoken_text().ok()?, path.spoken_text()))
}

/// The object that an event brings in its value.
pub(crate) fn object_of<'a>(event: &AtspiEvent<'a>) -> Option<ReferenceObject<'a>> {
    let (sender, file_path) = reference_in_value(event.input_value.input_value().ok()?)?;
    Some(ReferenceObject { sender, file_path })
}

// The text that an event brings in its value.
fn text_of<'a>(event: &AtspiEvent<'a>) -> Option<&'a str> {
    match event.input_value.input_value().ok()? {
        Amount::StringValue(text) => text.spoken_text().ok(),
        _ => None,
    }
}

// Read what an event says that has changed. Any other one does not talk of what the mirror keeps.
fn change_of<'a>(event: &AtspiEvent<'a>) -> Option<Change<'a>> {
    match event.class_kind {
        "Object" => change_of_object(event),
        "Window" => change_of_window(event),
        "Document" => change_of_document(event.value_type),
        "Terminal" if changes_geometry_terminal(event.value_type) => {
            Some(Change::Old(option_flags::OBSOLETE_GEOMETRY))
        }
        _ => None,
    }
}

fn change_of_object<'a>(event: &AtspiEvent<'a>) -> Option<Change<'a>> {
    Some(match event.value_type {
        "StateChanged" => Change::State {
            state: value_of_detail(event.detail),
            is_active: event.data1 != 0,
        },
        "PropertyChange" => change_of_property(event),
        "ChildrenChanged" => Change::Children {
            adds: match event.detail {
                "add" => Some(true),
                "remove" => Some(false),
                _ => None,
            },
            child: object_of(event),
            index: event.data1,
        },
        "AttributesChanged" => Change::Old(option_flags::OBSOLETE_ATTRIBUTES),
        "BoundsChanged" | "TextBoundsChanged" => Change::Old(option_flags::OBSOLETE_GEOMETRY),
        "TextAttributesChanged" => Change::TextFormat,
        _ => return None,
    })
}

fn change_of_property<'a>(event: &AtspiEvent<'a>) -> Change<'a> {
    let text = |field| Change::Text {
        field,
        text: text_of(event),
    };
    match event.detail {
        "accessible-name" => text(ObjectText::Name),
        "accessible-description" => text(ObjectText::Description),
        // ATK may emit its own numbering. GetRole returns the AT-SPI one.
        "accessible-role" => Change::Role,
        "accessible-parent" => Change::Parent(object_of(event)),
        detail if field_table(detail).is_some() => Change::Old(option_flags::OBSOLETE_TABLE),
        _ => Change::Unkept,
    }
}

fn change_of_window<'a>(event: &AtspiEvent<'a>) -> Option<Change<'a>> {
    let minimized = |is_active| Change::State {
        state: Some(State::Minimized as u32),
        is_active,
    };
    Some(match event.value_type {
        "PropertyChange" => change_of_property(event),
        "Restyle" => Change::Old(option_flags::OBSOLETE_ATTRIBUTES),
        // Stacking and shading change what the window covers and shows.
        "Move" | "Resize" | "Shade" | "Unshade" | "uUshade" | "Raise" | "Lower" => {
            Change::Old(option_flags::OBSOLETE_GEOMETRY)
        }
        "Reparent" => Change::Parent(object_of(event)),
        "Close" | "Destroy" => Change::Destroyed,
        "Minimize" => minimized(true),
        "Maximize" | "Restore" => minimized(false),
        _ => return None,
    })
}

fn change_of_document(value_type: &str) -> Option<Change<'static>> {
    Some(match value_type {
        "AttributesChanged" => Change::Old(option_flags::OBSOLETE_ATTRIBUTES),
        "ContentChanged" => Change::Old(option_flags::OBSOLETE_CHILDREN),
        "Reload" => Change::Old(
            option_flags::OBSOLETE_CHILDREN
                | option_flags::OBSOLETE_NAME
                | option_flags::OBSOLETE_DESCRIPTION
                | option_flags::OBSOLETE_ATTRIBUTES
                | option_flags::OBSOLETE_RELATIONS,
        ),
        "LoadStopped" | "LoadComplete" => Change::State {
            state: Some(State::Busy as u32),
            is_active: false,
        },
        _ => return None,
    })
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::tests_common::input_event;

    const BUS: &str = ":1.7";

    // Read what an event with this class, type and detail says that has changed.
    fn check(
        (class, kind, detail): (&str, &str, &str),
        child: Option<(&str, &str)>,
        expected: Option<Change<'_>>,
    ) {
        let bytes = input_event(class, BUS, "/object", kind, detail, 1, child);
        let message = MessageText::decode_message(&bytes).unwrap();
        let event = decode_event(&message).unwrap();
        assert_eq!(change_of(&event), expected, "{class} {kind} {detail}");
    }

    // The same words of the protocol mean other things in another class.
    #[test]
    fn each_event_is_told_in_the_words_of_the_mirror() {
        let state = |state: Option<State>, is_active| {
            let state = state.map(|state| state as u32);
            Some(Change::State { state, is_active })
        };
        let minimized = |is_active| state(Some(State::Minimized), is_active);
        let object = |kind, detail| ("Object", kind, detail);
        let window = |kind| ("Window", kind, "");
        let focused = state(Some(State::Focused), true);
        check(object("StateChanged", "focused"), None, focused);
        check(object("StateChanged", "strange"), None, state(None, true));
        check(window("Minimize"), None, minimized(true));
        check(window("Restore"), None, minimized(false));
        check(window("Destroy"), None, Some(Change::Destroyed));
        for loaded in ["LoadComplete", "LoadStopped"] {
            check(
                ("Document", loaded, ""),
                None,
                state(Some(State::Busy), false),
            );
        }
        for (detail, expected) in [
            ("accessible-role", Change::Role),
            ("accessible-value", Change::Unkept),
        ] {
            check(object("PropertyChange", detail), None, Some(expected));
        }
        check(
            object("TextAttributesChanged", ""),
            None,
            Some(Change::TextFormat),
        );
        check(object("TextCaretMoved", ""), None, None);
        check(("Document", "Minimize", ""), None, None);
    }

    // What the mirror cannot take from an event is marked as old, and only that.
    #[test]
    fn an_event_without_the_data_makes_it_old() {
        for (event, old) in [
            (
                ("Object", "PropertyChange", "accessible-table-summary"),
                option_flags::OBSOLETE_TABLE,
            ),
            (
                ("Object", "AttributesChanged", ""),
                option_flags::OBSOLETE_ATTRIBUTES,
            ),
            (
                ("Document", "ContentChanged", ""),
                option_flags::OBSOLETE_CHILDREN,
            ),
            (("Window", "Move", ""), option_flags::OBSOLETE_GEOMETRY),
        ] {
            check(event, None, Some(Change::Old(old)));
        }
    }

    // An event that brings an object names it, and one that brings something else does not.
    #[test]
    fn an_event_names_the_object_that_it_brings() {
        let object = ReferenceObject {
            sender: BUS,
            file_path: "/other",
        };
        for (value, expected) in [(Some((BUS, "/other")), Some(object)), (None, None)] {
            let parent = ("Object", "PropertyChange", "accessible-parent");
            check(parent, value, Some(Change::Parent(expected)));
            let window = ("Window", "Reparent", "");
            check(window, value, Some(Change::Parent(expected)));
            for (detail, adds) in [("add", Some(true)), ("remove", Some(false)), ("", None)] {
                let children = Change::Children {
                    adds,
                    child: expected,
                    index: 1,
                };
                check(("Object", "ChildrenChanged", detail), value, Some(children));
            }
        }
        // a name that is not a text has to be asked
        let name = Change::Text {
            field: ObjectText::Name,
            text: None,
        };
        check(
            ("Object", "PropertyChange", "accessible-name"),
            None,
            Some(name),
        );
    }
}
