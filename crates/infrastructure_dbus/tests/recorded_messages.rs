//! Messages recorded from GTK4, Firefox and Chromium on a private AT-SPI bus.

mod common;

use common::traversal::traverse;
use infrastructure_dbus::{Amount, MessageText, TypeMessage};

const PROVIDERS: [(&str, &[u8], &[u8]); 3] = [
    (
        "gtk4",
        include_bytes!("recorded/gtk4/registration.dbus"),
        include_bytes!("recorded/gtk4/focus.dbus"),
    ),
    (
        "firefox",
        include_bytes!("recorded/firefox/registration.dbus"),
        include_bytes!("recorded/firefox/focus.dbus"),
    ),
    (
        "chromium",
        include_bytes!("recorded/chromium/registration.dbus"),
        include_bytes!("recorded/chromium/focus.dbus"),
    ),
];

// Reads the sender of a recorded message as text.
fn sender(message: &MessageText<'_>) -> String {
    let Some(sender) = message.masthead().data_fields.sender else {
        panic!("the recorded message has no sender");
    };
    sender.text().map_or_else(|e| panic!("{e}"), str::to_owned)
}

// Decodes each application's root registration and checks its declared sender.
#[test]
fn recorded_registrations_decode() {
    for (provider, registration, _) in PROVIDERS {
        let message = MessageText::decode_message(registration).unwrap();
        assert!(message.validate_input().is_ok(), "{provider}");
        let masthead = message.masthead();
        assert_eq!(
            masthead.fixed.value_type,
            TypeMessage::CallMethod,
            "{provider}"
        );
        assert!(masthead.data_fields.validate_names().is_ok(), "{provider}");
        assert_eq!(
            masthead.data_fields.interface.unwrap().bytes(),
            b"org.a11y.atspi.Socket"
        );
        assert_eq!(masthead.data_fields.member.unwrap().bytes(), b"Embed");
        assert_eq!(masthead.data_fields.signature_body().bytes(), b"(so)");

        let mut input_values = message.input_values();
        let Some(Ok(Amount::Structure(mut plug))) = input_values.next() else {
            panic!("{provider}: expected the application reference");
        };
        let Some(Ok(Amount::StringValue(declared))) = plug.next() else {
            panic!("{provider}: expected the bus name");
        };
        assert_eq!(declared.text().unwrap(), sender(&message));
        let Some(Ok(Amount::DirectoryPath(root))) = plug.next() else {
            panic!("{provider}: expected the root path");
        };
        assert!(root.text().starts_with("/org/a11y/atspi/"), "{provider}");
        assert!(plug.next().is_none());
        assert!(input_values.next().is_none());
    }
}

// Decodes the first focus event of each application and walks its whole body.
#[test]
fn recorded_focus_events_decode() {
    for (provider, registration, focus) in PROVIDERS {
        let message = MessageText::decode_message(focus).unwrap();
        // the reader drops a message that does not pass this, before anybody looks at it
        assert!(message.validate_input().is_ok(), "{provider}");
        let masthead = message.masthead();
        assert_eq!(masthead.fixed.value_type, TypeMessage::Signal, "{provider}");
        assert!(masthead.data_fields.validate_names().is_ok(), "{provider}");
        assert_eq!(
            masthead.data_fields.interface.unwrap().bytes(),
            b"org.a11y.atspi.Event.Object"
        );
        assert_eq!(
            masthead.data_fields.member.unwrap().bytes(),
            b"StateChanged"
        );
        let registered = MessageText::decode_message(registration).unwrap();
        assert_eq!(sender(&message), sender(&registered), "{provider}");

        let mut input_values = message.input_values();
        let Some(Ok(Amount::StringValue(kind))) = input_values.next() else {
            panic!("{provider}: expected the state name");
        };
        assert_eq!(kind.text().unwrap(), "focused");
        assert!(matches!(input_values.next(), Some(Ok(Amount::I32(1)))));
        for value in input_values {
            traverse(value.unwrap()).unwrap();
        }

        let mut message_body = message.message_body();
        message_body
            .skip_signature(masthead.data_fields.signature_body())
            .unwrap();
        assert_eq!(message_body.remaining(), 0, "{provider}");
    }
}
