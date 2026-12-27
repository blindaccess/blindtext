//! Additions and removals of applications on the accessibility bus, and the notice that
//! registration is available.
//!
//! Two notices say that an application arrived or left: `children-changed` of the desktop (add and
//! remove) and `NameOwnerChanged` of the bus when its owner disappears (remove). `Socket.Available`
//! is not an addition: the registry emits it to say it is (again) available, for example after
//! `at-spi2-registryd` restarts; the reader must register its events again and rediscover the
//! applications. Everything is read from the signal, without querying anything and without
//! allocating memory.

use infrastructure_dbus::{Amount, MessageText, TypeMessage};

use crate::input_event::decode_event;
use crate::mirror::events::reference_in_value;

/// Desktop path, the root object of the registry.
pub const PATH_DESKTOP: &str = "/org/a11y/atspi/accessible/root";
/// Well-known name of the registry on the accessibility bus.
const NAME_RECORD: &str = crate::event_list::RECORD_DESTINATION;
/// Interface of `Available`.
pub const INTERFACE_SOCKET: &str = "org.a11y.atspi.Socket";
/// Bus interface, owner of `NameOwnerChanged`.
pub const INTERFACE_BUS: &str = "org.freedesktop.DBus";
/// Interface of the object events, among them `children-changed`.
const INTERFACE_EVENT_OBJECT: &str = "org.a11y.atspi.Event.Object";

/// What happened to an application; the text is its unique name on the bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeApplication<'a> {
    New(&'a str),
    Exited(&'a str),
}

/// Which signal produced the change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceChange {
    /// `children-changed` of the desktop.
    Desktop,
    /// `NameOwnerChanged` of the bus.
    Owner,
}

/// What a registry or bus signal announces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeRecord<'a> {
    /// An application arrived or left.
    ApplicationInstance(ChangeApplication<'a>, SourceChange),
    /// `Socket.Available` of the registry: events must be registered and applications rediscovered.
    RecordAvailable,
}

/// Reads whether the signal announces an application addition or removal, or that the registry is
/// available. Any other signal gives `None`.
#[must_use]
pub fn detect_notice<'a>(correspondence: &MessageText<'a>) -> Option<NoticeRecord<'a>> {
    let masthead = correspondence.masthead();
    if masthead.fixed.value_type != TypeMessage::Signal {
        return None;
    }
    let data_fields = &masthead.data_fields;
    let interface = data_fields.interface?.spoken_text().ok()?;
    let member = data_fields.member?.spoken_text().ok()?;
    match (interface, member) {
        (INTERFACE_SOCKET, "Available") => {
            record_available(correspondence).then_some(NoticeRecord::RecordAvailable)
        }
        (INTERFACE_BUS, "NameOwnerChanged") => from_bus(correspondence)
            .map(|c| NoticeRecord::ApplicationInstance(c, SourceChange::Owner)),
        // The header already says whether it is `children-changed` of the desktop: the other events
        // are not decoded here.
        (INTERFACE_EVENT_OBJECT, "ChildrenChanged")
            if data_fields
                .file_path
                .map(infrastructure_dbus::DirectoryPath::spoken_text)
                == Some(PATH_DESKTOP) =>
        {
            from_desktop(correspondence)
                .map(|c| NoticeRecord::ApplicationInstance(c, SourceChange::Desktop))
        }
        _ => None,
    }
}

/// The name that sent a message. The bus writes it, so nobody can invent it.
pub(crate) fn sender_of<'a>(correspondence: &MessageText<'a>) -> Option<&'a str> {
    let sender = correspondence.masthead().data_fields.sender;
    sender.and_then(|sender| sender.spoken_text().ok())
}

/// Whether a message comes from this name.
pub(crate) fn sender_is(correspondence: &MessageText<'_>, name: &str) -> bool {
    sender_of(correspondence) == Some(name)
}

fn from_desktop<'a>(correspondence: &MessageText<'a>) -> Option<ChangeApplication<'a>> {
    let input_event = decode_event(correspondence).ok()?;
    // detect_notice already checked the event interface, member and root path.
    // Application roots share the desktop path and also add or remove their own windows.
    let (bus, file_path) = reference_in_value(input_event.input_value.input_value().ok()?)?;
    if bus == input_event.accessible_object.sender || file_path != PATH_DESKTOP {
        return None;
    }
    match input_event.detail {
        "add" => Some(ChangeApplication::New(bus)),
        "remove" => Some(ChangeApplication::Exited(bus)),
        _ => None,
    }
}

/// `Available (so)` counts only if it concerns the registry: the signal is at the desktop root, the
/// body reference is that same root, and its bus is the registry's name or the sender's. Measured
/// on real GNOME (at-spi 2.62): the body carries `("org.a11y.atspi.Registry", root)`, the
/// well-known name and not the unique one. It does not check who owns the name: that would be one
/// more request, and the worst a false notice causes is repeating the registration, which is
/// idempotent.
fn record_available(correspondence: &MessageText<'_>) -> bool {
    let data_fields = &correspondence.masthead().data_fields;
    let path_signal = data_fields
        .file_path
        .map(infrastructure_dbus::DirectoryPath::spoken_text);
    let sender = data_fields.sender.and_then(|r| r.spoken_text().ok());
    let reference = correspondence
        .input_values()
        .next()
        .and_then(Result::ok)
        .and_then(reference_in_value);
    match (path_signal, sender, reference) {
        (Some(PATH_DESKTOP), Some(sender), Some((bus, file_path))) => {
            (bus == NAME_RECORD || bus == sender) && file_path == PATH_DESKTOP
        }
        _ => false,
    }
}

// Believe a change of owner only when the bus itself says it.
fn from_bus<'a>(correspondence: &MessageText<'a>) -> Option<ChangeApplication<'a>> {
    sender_is(correspondence, INTERFACE_BUS).then(|| from_owner(correspondence))?
}

fn from_owner<'a>(correspondence: &MessageText<'a>) -> Option<ChangeApplication<'a>> {
    let mut input_values = correspondence.input_values();
    let (
        Amount::StringValue(object_name),
        Amount::StringValue(former),
        Amount::StringValue(new_item),
    ) = (
        input_values.next()?.ok()?,
        input_values.next()?.ok()?,
        input_values.next()?.ok()?,
    )
    else {
        return None;
    };
    let (object_name, former, new_item) = (
        object_name.spoken_text().ok()?,
        former.spoken_text().ok()?,
        new_item.spoken_text().ok()?,
    );
    // Only unique names that lose their owner count.
    (object_name.starts_with(':') && !former.is_empty() && new_item.is_empty())
        .then_some(ChangeApplication::Exited(object_name))
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::tests_common::{input_event, owner_changed, socket_available};

    fn read_from(bytes: &[u8]) -> Option<(ChangeApplication<'_>, SourceChange)> {
        match detect_notice(&MessageText::decode_message(bytes).unwrap()) {
            Some(NoticeRecord::ApplicationInstance(change_event, origin_state)) => {
                Some((change_event, origin_state))
            }
            _ => None,
        }
    }

    fn notice(bytes: &[u8]) -> Option<NoticeRecord<'_>> {
        detect_notice(&MessageText::decode_message(bytes).unwrap())
    }

    #[test]
    fn desktop_children_changed_registers_and_removes_children() {
        let addition = input_event(
            "Object",
            ":1.1",
            PATH_DESKTOP,
            "ChildrenChanged",
            "add",
            0,
            Some((":1.9", "/org/a11y/atspi/accessible/root")),
        );
        assert_eq!(
            read_from(&addition),
            Some((ChangeApplication::New(":1.9"), SourceChange::Desktop))
        );
        let removal_event = input_event(
            "Object",
            ":1.1",
            PATH_DESKTOP,
            "ChildrenChanged",
            "remove",
            0,
            Some((":1.9", "/org/a11y/atspi/accessible/root")),
        );
        assert_eq!(
            read_from(&removal_event),
            Some((ChangeApplication::Exited(":1.9"), SourceChange::Desktop))
        );
    }

    // Closing a Thunderbird window must keep the mail application registered.
    #[test]
    fn ignores_window_changes_at_application_root() {
        for detail in ["add", "remove"] {
            for child in [
                (":1.9", "/org/a11y/atspi/accessible/128"),
                (":1.9", PATH_DESKTOP),
                (":1.8", "/org/a11y/atspi/accessible/128"),
            ] {
                let event = input_event(
                    "Object",
                    ":1.9",
                    PATH_DESKTOP,
                    "ChildrenChanged",
                    detail,
                    0,
                    Some(child),
                );
                assert_eq!(read_from(&event), None);
            }
        }
    }

    #[test]
    fn ignores_children_changed_for_other_object_or_missing_reference() {
        let other_item = input_event(
            "Object",
            ":1.1",
            "/org/a11y/atspi/accessible/5",
            "ChildrenChanged",
            "add",
            0,
            Some((":1.9", "/x")),
        );
        assert_eq!(read_from(&other_item), None);
        let without_reference = input_event(
            "Object",
            ":1.1",
            PATH_DESKTOP,
            "ChildrenChanged",
            "add",
            0,
            None,
        );
        assert_eq!(read_from(&without_reference), None);
    }

    #[test]
    fn registry_socket_available_is_not_an_addition() {
        let bytes = socket_available(":1.9", ":1.9");
        assert_eq!(notice(&bytes), Some(NoticeRecord::RecordAvailable));
        // As the real registry sends it: the well-known name in the reference, the sender's unique
        // one.
        let real = socket_available(":1.9", "org.a11y.atspi.Registry");
        assert_eq!(notice(&real), Some(NoticeRecord::RecordAvailable));
        // And through the additions path nothing is read.
        assert_eq!(read_from(&bytes), None);
    }

    #[test]
    fn ignores_socket_available_for_non_sender_reference() {
        // The reference's bus is not the sender's: it is not the registry announcing itself.
        assert_eq!(notice(&socket_available(":1.9", ":1.10")), None);
    }

    #[test]
    fn name_owner_changed_counts_only_unique_name_departure() {
        assert_eq!(
            read_from(&owner_changed(":1.9", ":1.9", "")),
            Some((ChangeApplication::Exited(":1.9"), SourceChange::Owner))
        );
        // Name addition, domain name and owner change are not removals.
        assert_eq!(read_from(&owner_changed(":1.9", "", ":1.9")), None);
        assert_eq!(read_from(&owner_changed("org.ejemplo", ":1.9", "")), None);
        assert_eq!(read_from(&owner_changed(":1.9", ":1.9", ":1.10")), None);
    }
}
