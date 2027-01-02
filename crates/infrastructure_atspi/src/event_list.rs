//! Initial list of events that blindtext asks the registry for, and the bus rules to receive them.
//!
//! Without `RegisterEvent` toolkits do not emit, and without `AddMatch` the bus does not deliver
//! (`docs/referencia/01-atspi-bus-y-registro.md`, `docs/referencia/03-atspi-eventos.md`).

/// Name of the registry on the accessibility bus.
pub const RECORD_DESTINATION: &str = "org.a11y.atspi.Registry";
/// Path of the registry, where `RegisterEvent` and `DeregisterEvent` live.
pub const RECORD_PATH: &[u8] = b"/org/a11y/atspi/registry";

/// One `AddMatch` rule per event interface the reader listens to.
pub const RULES_ADD_MATCH: [&str; 11] = [
    "type='signal',interface='org.a11y.atspi.Event.Object'",
    "type='signal',interface='org.a11y.atspi.Event.Window'",
    "type='signal',interface='org.a11y.atspi.Event.Focus'",
    "type='signal',interface='org.a11y.atspi.Event.Document'",
    "type='signal',interface='org.a11y.atspi.Event.Terminal'",
    "type='signal',sender='org.a11y.atspi.Registry',interface='org.a11y.atspi.Event.Mouse'",
    "type='signal',sender='org.a11y.atspi.Registry',interface='org.a11y.atspi.Event.Keyboard',member='Modifiers'",
    "type='signal',sender='org.a11y.atspi.Registry',interface='org.a11y.atspi.Keyboard',member='Modifiers'",
    // The cache announces additions and removals of objects, and that `GetItems` can now be
    // requested.
    "type='signal',interface='org.a11y.atspi.Cache'",
    // Says when an application leaves the bus, to remove it from the mirror.
    "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged'",
    // An application that starts after the reader announces that its root is now available.
    "type='signal',interface='org.a11y.atspi.Socket',member='Available'",
];

/// Events requested at startup, in the form `class_kind:value_type:detail` of `RegisterEvent`. An event
/// without detail covers all its details.
pub const EVENTS_INITIAL: [&str; 56] = [
    "object:state-changed",
    "object:children-changed",
    "object:property-change",
    "object:attributes-changed",
    "object:active-descendant-changed",
    "object:selection-changed",
    "object:text-caret-moved",
    "object:text-changed",
    "object:text-attributes-changed",
    "object:text-bounds-changed",
    "object:text-selection-changed",
    "object:model-changed",
    "object:row-inserted",
    "object:row-reordered",
    "object:row-deleted",
    "object:column-inserted",
    "object:column-reordered",
    "object:column-deleted",
    "object:link-selected",
    "object:bounds-changed",
    "object:announcement",
    "window:create",
    "window:destroy",
    "window:activate",
    "window:deactivate",
    "window:property-change",
    "window:minimize",
    "window:maximize",
    "window:restore",
    "window:close",
    "window:reparent",
    "window:move",
    "window:resize",
    "window:shade",
    "window:unshade",
    "window:raise",
    "window:lower",
    "window:restyle",
    "window:title-changed",
    "focus:",
    "document:load-complete",
    "document:load-stopped",
    "document:reload",
    "document:content-changed",
    "document:page-changed",
    "document:attributes-changed",
    "terminal:line-changed",
    "terminal:application-changed",
    "terminal:columncount-changed",
    "terminal:linecount-changed",
    "terminal:charwidth-changed",
    REVIEW_EVENT,
    // The X11 registry uses these events to enable pointer polling.
    "mouse:abs",
    "mouse:rel",
    "mouse:button",
    "keyboard:modifiers",
];

const DESKTOP_INPUT_EVENTS: usize = 4;
pub(crate) const REVIEW_EVENT: &str = "object:visible-data-changed";

// Geometry invalidation is always active. Only diagnostics poll X11 input.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn reader_events() -> &'static [&'static str] {
    &EVENTS_INITIAL[..EVENTS_INITIAL.len() - DESKTOP_INPUT_EVENTS - 1]
}

/// Avoids requesting X11 polling on Wayland, even when `XWayland` exists.
#[must_use]
pub fn session_events() -> &'static [&'static str] {
    let explicit = std::env::var("XDG_SESSION_TYPE").ok();
    let x11 = match explicit.as_deref() {
        Some("x11") => true,
        Some("wayland") => false,
        _ => {
            std::env::var_os("DISPLAY").is_some()
                && std::env::var_os("WAYLAND_DISPLAY").is_none()
                && std::env::var_os("WAYLAND_SOCKET").is_none()
        }
    };
    if x11 {
        &EVENTS_INITIAL
    } else {
        &EVENTS_INITIAL[..EVENTS_INITIAL.len() - DESKTOP_INPUT_EVENTS]
    }
}

/// Properties requested within the event (`RegisterEvent`, second argument).
pub const PROPERTIES_REQUESTED: [&str; 3] = ["Name", "Description", "Parent"];

#[cfg(test)]
mod test_suite {
    use super::*;
    #[test]
    fn requested_properties_use_atk_bridge_format() {
        // atk-bridge looks up the `Accessible` member without a prefix, and the rest with `text.`,
        // `value.`
        let mut requested = PROPERTIES_REQUESTED;
        requested.sort_unstable();
        assert_eq!(requested, ["Description", "Name", "Parent"]);
    }

    // Only review needs visible data, while the mirror always tracks geometry.
    #[test]
    fn reader_keeps_geometry_without_polling_the_pointer() {
        let events = reader_events();
        assert!(events.contains(&"object:bounds-changed"));
        assert!(events.contains(&"object:text-bounds-changed"));
        assert!(!events.contains(&REVIEW_EVENT));
        assert!(!events.iter().any(|name| name.starts_with("mouse:")));
        assert!(session_events().contains(&REVIEW_EVENT));
    }

    #[test]
    fn duplicate_events_and_rules_are_rejected() {
        for (item_index, event_name) in EVENTS_INITIAL.iter().enumerate() {
            assert!(
                !EVENTS_INITIAL[..item_index].contains(event_name),
                "{event_name}"
            );
        }
        for (item_index, rule_set) in RULES_ADD_MATCH.iter().enumerate() {
            assert!(
                !RULES_ADD_MATCH[..item_index].contains(rule_set),
                "{rule_set}"
            );
        }
    }

    #[test]
    fn rules_cover_cache_and_owner_changes() {
        assert!(RULES_ADD_MATCH.iter().any(|r| r.contains("atspi.Cache")));
        assert!(
            RULES_ADD_MATCH
                .iter()
                .any(|r| r.contains("NameOwnerChanged"))
        );
        assert!(
            RULES_ADD_MATCH
                .iter()
                .any(|r| r.contains("atspi.Socket") && r.contains("Available"))
        );
    }

    #[test]
    fn each_event_uses_its_interface_rule() {
        for event_name in EVENTS_INITIAL {
            let class_kind = event_name.split(':').next().unwrap_or("");
            let interface = format!("interface='org.a11y.atspi.Event.{}'", uppercase(class_kind));
            assert!(
                RULES_ADD_MATCH
                    .iter()
                    .any(|rule_set| rule_set.contains(&interface)),
                "sin regla para {event_name}"
            );
        }
    }

    fn uppercase(name: &str) -> String {
        let mut letters = name.chars();
        letters
            .next()
            .map_or_default(|first_entry| first_entry.to_uppercase().chain(letters).collect())
    }
}
