//! Filter for events of inactive applications, before decoding the body.
//!
//! Looks only at the header: interface and sender. An inactive application is one the mirror has
//! not registered; its events are not decoded.

use accessible_mirror::Mirror;
use infrastructure_dbus::MessageText;

use crate::input_event::{PREFIX_INTERFACE_EVENT, REGISTRY_KEYBOARD};

/// Says whether it is worth decoding the body. What is not an event passes; an event from an
/// application the mirror does not know, or with no sender, does not.
#[must_use]
pub fn must_decode(mirror: &Mirror, correspondence: &MessageText<'_>) -> bool {
    let data_fields = &correspondence.masthead().data_fields;
    let Some(interface) = data_fields
        .interface
        .and_then(|interface| interface.spoken_text().ok())
    else {
        return false;
    };
    if registry_input(interface) || !interface.starts_with(PREFIX_INTERFACE_EVENT) {
        return true;
    }
    data_fields
        .sender
        .and_then(|sender| sender.spoken_text().ok())
        .is_some_and(|sender| mirror.application_layer(sender).is_some())
}

// The registry's input signals do not belong to an application of the mirror.
pub(crate) fn registry_input(interface: &str) -> bool {
    matches!(
        interface,
        "org.a11y.atspi.Event.Mouse" | "org.a11y.atspi.Event.Keyboard" | REGISTRY_KEYBOARD
    )
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::tests_common::{input_event, owner_changed};
    use accessible_mirror::LimitsMirror;

    fn mirror_with(bus: &str) -> Mirror {
        let mut mirror = Mirror::new(LimitsMirror {
            applications: 4,
            objects_per_application: 16,
            bytes_arena: 4096,
        })
        .unwrap();
        mirror.register_application(bus).unwrap();
        mirror
    }

    #[test]
    fn active_application_event_is_decoded() {
        let bytes = input_event(
            "Object",
            ":1.7",
            "/org/a11y/atspi/accessible/3",
            "StateChanged",
            "focused",
            1,
            None,
        );
        assert!(must_decode(
            &mirror_with(":1.7"),
            &MessageText::decode_message(&bytes).unwrap()
        ));
    }

    #[test]
    fn event_from_inactive_application_is_discarded() {
        let bytes = input_event(
            "Object",
            ":1.8",
            "/org/a11y/atspi/accessible/3",
            "StateChanged",
            "focused",
            1,
            None,
        );
        assert!(!must_decode(
            &mirror_with(":1.7"),
            &MessageText::decode_message(&bytes).unwrap()
        ));
    }

    #[test]
    fn non_event_messages_are_passed_through() {
        let bytes = owner_changed(":1.9", ":1.9", "");
        assert!(must_decode(
            &mirror_with(":1.7"),
            &MessageText::decode_message(&bytes).unwrap()
        ));
    }
}
