//! Turns an event of the bus into what happened, so that nobody else has to know its names.

use domain::{
    AccessibleEvent, ChangeText, ChildChange, DocumentChange, EventText, EventValue, Happening,
    ObjectProperty, State, WindowChange,
};
use infrastructure_dbus::Amount;

use crate::input_event::{AtspiEvent, updates_terminal};
use crate::mirror_feed::object_of;
use crate::property_table::field_table;
use crate::states::{state_of_value, value_of_detail};

/// What an event tells. It reserves no memory, and does not look at the texts.
#[must_use]
pub fn translate<'a>(event: &AtspiEvent<'a>) -> AccessibleEvent<'a> {
    let what = match event.class_kind {
        "Object" => object_event(event),
        "Focus" => Some(Happening::Focus),
        "Window" => window_event(event),
        "Document" => document_event(event.value_type),
        "Terminal" => updates_terminal(event.value_type).then_some(Happening::View),
        _ => None,
    };
    AccessibleEvent {
        source: event.accessible_object,
        is_system: event.operating_system,
        what: what.unwrap_or(Happening::Other),
    }
}

// What happened to an object that is not a window.
fn object_event<'a>(event: &AtspiEvent<'a>) -> Option<Happening<'a>> {
    if event.value_type.starts_with("Text") {
        return text_event(event);
    }
    Some(match event.value_type {
        "StateChanged" => return state_event(event),
        "PropertyChange" => property_event(event),
        "ChildrenChanged" => Happening::Child(child_change(event.detail), object_of(event)),
        "ActiveDescendantChanged" => Happening::ActiveDescendant(object_of(event)),
        "SelectionChanged" => Happening::ChosenItems,
        "LinkSelected" => Happening::Link(event.data1),
        "Announcement" => Happening::Announcement {
            text: text_of(event),
            urgency: event.data1,
        },
        "BoundsChanged" | "VisibleDataChanged" => Happening::View,
        _ => return None,
    })
}

fn state_event(event: &AtspiEvent<'_>) -> Option<Happening<'static>> {
    let is_on = event.data1 != 0;
    state_named(event.detail).map(|state| Happening::State { state, is_on })
}

// What happened to the text of an object.
fn text_event<'a>(event: &AtspiEvent<'a>) -> Option<Happening<'a>> {
    Some(match event.value_type {
        "TextChanged" => Happening::Text {
            change: text_change(event.detail)?,
            start: event.data1,
            length: event.data2,
            text: text_of(event),
        },
        "TextCaretMoved" => Happening::Caret(event.data1),
        "TextSelectionChanged" => Happening::TextSelection,
        "TextAttributesChanged" => Happening::TextFormat,
        "TextBoundsChanged" => Happening::View,
        _ => return None,
    })
}

fn window_event<'a>(event: &AtspiEvent<'a>) -> Option<Happening<'a>> {
    let change = match event.value_type {
        "Create" => WindowChange::Created,
        "Activate" => WindowChange::Activated,
        "Deactivate" => WindowChange::Deactivated,
        "Minimize" => WindowChange::Minimized,
        "Restore" => WindowChange::Restored,
        "Close" => WindowChange::Closed,
        "Destroy" => WindowChange::Destroyed,
        _ => return None,
    };
    Some(Happening::Window(change, text_of(event)))
}

fn document_event(value_type: &str) -> Option<Happening<'static>> {
    Some(Happening::Document(match value_type {
        "LoadComplete" => DocumentChange::Loaded,
        "Reload" => DocumentChange::Reloaded,
        "LoadStopped" => DocumentChange::Stopped,
        _ => return None,
    }))
}

fn property_event<'a>(event: &AtspiEvent<'a>) -> Happening<'a> {
    let property = match event.detail {
        "accessible-name" => ObjectProperty::Name,
        "accessible-description" => ObjectProperty::Description,
        "accessible-role" => ObjectProperty::Role,
        "accessible-parent" => ObjectProperty::Parent,
        "accessible-value" => ObjectProperty::Value,
        detail => {
            return field_table(detail).map_or(
                Happening::Property(ObjectProperty::Other, EventValue::Nothing),
                |field| Happening::Table(field, value_of(event)),
            );
        }
    };
    Happening::Property(property, value_of(event))
}

// Some applications add something after a bar, which does not change what was done.
fn before_bar(detail: &str) -> &str {
    detail.split('/').next().unwrap_or_default()
}

fn text_change(detail: &str) -> Option<ChangeText> {
    match before_bar(detail) {
        "insert" => Some(ChangeText::Insertion),
        "delete" => Some(ChangeText::Deletion),
        _ => None,
    }
}

fn child_change(detail: &str) -> ChildChange {
    match before_bar(detail) {
        "add" => ChildChange::Added,
        "remove" => ChildChange::Removed,
        _ => ChildChange::Other,
    }
}

// The state of a name. The usual ones go first, because this runs for each event of each batch.
fn state_named(detail: &str) -> Option<State> {
    match detail {
        "focused" => Some(State::Focused),
        "showing" => Some(State::VisibleInScreen),
        "visible" => Some(State::Visible),
        "selected" => Some(State::Picked),
        "defunct" => Some(State::Obsolete),
        _ => value_of_detail(detail).and_then(state_of_value),
    }
}

// The value of an event as a text that nobody has looked at yet.
fn text_of<'a>(event: &AtspiEvent<'a>) -> EventText<'a> {
    let value = event.input_value.input_value();
    EventText::new(match value {
        Ok(Amount::StringValue(text)) => Some(text.bytes()),
        _ => None,
    })
}

fn value_of<'a>(event: &AtspiEvent<'a>) -> EventValue<'a> {
    match event.input_value.input_value() {
        Ok(Amount::StringValue(text)) => EventValue::Text(EventText::new(Some(text.bytes()))),
        Ok(Amount::Structure(_)) => {
            object_of(event).map_or(EventValue::Nothing, EventValue::Object)
        }
        _ => EventValue::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use domain::FieldTable;
    use infrastructure_dbus::MessageText;

    use super::*;
    use crate::input_event::decode_event;
    use crate::tests_common::input_event;

    // Build an event of the bus and look at what it tells.
    fn told(
        (class, kind, detail): (&str, &str, &str),
        data: i32,
        check: impl FnOnce(&AccessibleEvent<'_>),
    ) {
        let bytes = input_event([class, kind], [":1.7", "/3"], detail, data, None);
        let message = MessageText::decode_message(&bytes).unwrap();
        check(&translate(&decode_event(&message).unwrap()));
    }

    // A state is told by its name, and one that nobody knows tells nothing.
    #[test]
    fn each_state_has_its_name() {
        for (name, data, state) in [
            ("focused", 1, Some(State::Focused)),
            ("showing", 0, Some(State::VisibleInScreen)),
            ("selected", 1, Some(State::Picked)),
            ("defunct", 1, Some(State::Obsolete)),
            ("busy", 0, Some(State::Busy)),
            ("modal", 1, Some(State::Modal)),
            ("iconified", 1, Some(State::Minimized)),
            ("no-such-state", 1, None),
        ] {
            let is_on = data == 1;
            let what = state.map_or(Happening::Other, |state| Happening::State { state, is_on });
            told(("Object", "StateChanged", name), data, |event| {
                assert_eq!(event.what, what, "{name}");
            });
        }
    }

    // Each name of the bus has its meaning.
    #[test]
    fn each_event_says_what_happened() {
        let reloaded = Happening::Document(DocumentChange::Reloaded);
        for (names, data, what) in [
            (("Object", "TextCaretMoved", ""), 9, Happening::Caret(9)),
            (("Object", "LinkSelected", ""), 2, Happening::Link(2)),
            (
                ("Object", "SelectionChanged", ""),
                0,
                Happening::ChosenItems,
            ),
            (("Object", "TextBoundsChanged", ""), 0, Happening::View),
            (("Terminal", "LineChanged", ""), 0, Happening::View),
            (("Focus", "Focus", ""), 0, Happening::Focus),
            (("Document", "Reload", ""), 0, reloaded),
            (("Mouse", "Abs", ""), 0, Happening::Other),
        ] {
            told(names, data, |event| {
                assert_eq!(event.what, what, "{names:?}");
            });
        }
        told(("Window", "Minimize", ""), 0, |event| {
            let what = event.what;
            assert!(matches!(
                what,
                Happening::Window(WindowChange::Minimized, _)
            ));
        });
    }

    // Every property is told apart, those of a table too.
    #[test]
    fn each_property_has_its_name() {
        for (name, property) in [
            ("accessible-name", ObjectProperty::Name),
            ("accessible-role", ObjectProperty::Role),
            ("accessible-value", ObjectProperty::Value),
            ("no-such-property", ObjectProperty::Other),
        ] {
            told(("Object", "PropertyChange", name), 0, |event| {
                assert_eq!(event.property(), Some(property), "{name}");
            });
        }
        told(
            ("Object", "PropertyChange", "accessible-table-summary"),
            0,
            |event| {
                assert!(matches!(
                    event.what,
                    Happening::Table(FieldTable::Summary, _)
                ));
            },
        );
    }

    // The browsers mark what the page does by itself, in two ways.
    #[test]
    fn the_mark_of_the_page_does_not_hide_the_change() {
        for (detail, is_system) in [
            ("insert", false),
            ("insert:system", true),
            ("insert/system", true),
        ] {
            told(("Object", "TextChanged", detail), 4, |event| {
                assert_eq!(event.is_system, is_system);
                assert!(matches!(
                    event.what,
                    Happening::Text {
                        change: ChangeText::Insertion,
                        start: 4,
                        ..
                    }
                ));
            });
        }
        told(("Object", "ChildrenChanged", "add/system"), 0, |event| {
            assert!(matches!(
                event.what,
                Happening::Child(ChildChange::Added, _)
            ));
        });
    }
}
