//! Checks who may call the interface and what each call changes.
#![allow(clippy::unwrap_used)]

use super::answers::{OWNER_SERIAL, RULE_SERIAL};
use super::*;

const OWNER: &str = ":1.7";
const DENIED: Reply = Reply::Refused("org.freedesktop.DBus.Error.AccessDenied");
const INVALID: Reply = Reply::Refused("org.freedesktop.DBus.Error.InvalidArgs");
const UNKNOWN: Reply = Reply::Refused("org.freedesktop.DBus.Error.UnknownMethod");

/// Writes a call as the bus would deliver it.
fn call(sender: &str, member: &str, grabs: Option<GrabLists>) -> Vec<u8> {
    let signature = if grabs.is_some() {
        &b"aua(uu)"[..]
    } else {
        b""
    };
    let fields = DataFields {
        sender: Some(StringValue::of_text(sender)),
        ..DataFields::call_method(
            Some(MANAGER),
            DirectoryPath::new(MANAGER_PATH).unwrap(),
            INTERFACE,
            member,
            MethodSignature::new(signature).unwrap(),
        )
    };
    let mut buffer = vec![0; 32 * 1024];
    let mut message =
        WriterMessage::call_method(&mut buffer, OrderBytes::Small, 9, &fields).unwrap();
    if let Some((modifiers, keystrokes)) = grabs {
        write_grabs(message.message_body(), &modifiers, &keystrokes);
    }
    message.complete().unwrap().to_vec()
}

/// Writes both lists of `SetKeyGrabs`.
fn write_grabs(
    body: &mut infrastructure_dbus::Writer<'_>,
    modifiers: &[u32],
    keystrokes: &[(u32, u32)],
) {
    let list = body.open_list(TypeUnique::new(b"u").unwrap()).unwrap();
    for symbol in modifiers {
        body.write_u32(*symbol).unwrap();
    }
    body.close_list(list).unwrap();
    let list = body.open_list(TypeUnique::new(b"(uu)").unwrap()).unwrap();
    for (symbol, state) in keystrokes {
        body.open_structure().unwrap();
        body.write_u32(*symbol).unwrap();
        body.write_u32(*state).unwrap();
        body.close_structure();
    }
    body.close_list(list).unwrap();
}

/// Applies a call and returns its answer.
fn answer(bytes: &[u8], request: &mut Request, reader: Option<&str>) -> Reply {
    authorize(
        &MessageText::decode_message(bytes).unwrap(),
        request,
        reader,
    )
}

#[test]
fn only_the_owner_of_the_reader_name_is_obeyed() {
    let mut request = Request::default();
    let grab = call(OWNER, "GrabKeyboard", None);
    assert_eq!(answer(&grab, &mut request, None), DENIED);
    assert_eq!(answer(&grab, &mut request, Some(":1.70")), DENIED);
    assert_eq!(request, Request::default());
    assert_eq!(answer(&grab, &mut request, Some(OWNER)), Reply::Done);
    assert!(request.everything);
}

#[test]
fn anybody_may_check_that_the_service_is_alive() {
    let mut buffer = [0; MESSAGE];
    let ping = infrastructure_dbus::ObjectDiagnostic {
        destination: Some(MANAGER),
        path: DirectoryPath::new(MANAGER_PATH).unwrap(),
    }
    .ping(&mut buffer, OrderBytes::Small, 5)
    .unwrap();
    let mut request = Request::default();
    assert_eq!(answer(ping, &mut request, None), Reply::Done);
}

#[test]
fn each_call_changes_only_its_part() {
    let mut request = Request::default();
    let grabs = (vec![0xFF63], vec![(0x61, 4), (0x62, 0)]);
    let calls = [
        call(OWNER, "WatchKeyboard", None),
        call(OWNER, "SetKeyGrabs", Some(grabs.clone())),
        call(OWNER, "GrabKeyboard", None),
        call(OWNER, "UngrabKeyboard", None),
    ];
    for bytes in calls {
        assert_eq!(answer(&bytes, &mut request, Some(OWNER)), Reply::Done);
    }
    assert!(request.watch && !request.everything);
    assert_eq!(
        (request.modifiers.clone(), request.keystrokes.clone()),
        grabs
    );
    let unwatch = call(OWNER, "UnwatchKeyboard", None);
    assert_eq!(answer(&unwatch, &mut request, Some(OWNER)), Reply::Done);
    assert!(!request.watch && !request.keystrokes.is_empty());
}

#[test]
fn a_malformed_or_oversized_call_changes_nothing() {
    let mut request = Request::default();
    let without_lists = call(OWNER, "SetKeyGrabs", None);
    let oversized = call(
        OWNER,
        "SetKeyGrabs",
        Some((vec![1; GRAB_LIMIT + 1], vec![])),
    );
    let grab = call(OWNER, "GrabKeyboard", Some((vec![1], vec![])));
    let watch = call(OWNER, "WatchKeyboard", Some((vec![], vec![])));
    for bytes in [without_lists, oversized, grab, watch] {
        assert_eq!(answer(&bytes, &mut request, Some(OWNER)), INVALID);
    }
    let unknown = call(OWNER, "Other", None);
    assert_eq!(answer(&unknown, &mut request, Some(OWNER)), UNKNOWN);
    assert_eq!(request, Request::default());
}

// Gives the same signal as the bus does, which adds who sent it.
fn delivered(bytes: &[u8], sender: &str) -> Vec<u8> {
    let message = MessageText::decode_message(bytes).unwrap();
    let fields = DataFields {
        sender: Some(StringValue::of_text(sender)),
        ..message.masthead().data_fields
    };
    let mut buffer = vec![0; MESSAGE];
    let mut signal =
        WriterMessage::event_signal(&mut buffer, OrderBytes::Small, 3, &fields).unwrap();
    let (mut read, body) = (message.message_body(), signal.message_body());
    body.write_boolean(read.read_boolean().unwrap()).unwrap();
    for _ in 0..3 {
        body.write_u32(read.read_u32().unwrap()).unwrap();
    }
    body.write_u16(read.read_u16().unwrap()).unwrap();
    signal.complete().unwrap().to_vec()
}

// The signal goes through the decoder of the reader, which looks at all that it has to say.
#[test]
fn the_reader_reads_the_key_that_the_service_writes() {
    const SERVICE: &str = ":1.42";
    for pressed in [true, false] {
        let key = Key {
            code: 30,
            symbol: 0x41,
            state: 1,
            pressed,
            time: std::time::Duration::ZERO,
        };
        let found = Translated {
            symbol: 0x41,
            character: 0x61,
            state: 1,
        };
        let mut buffer = [0; MESSAGE];
        let bytes = write_key(&mut buffer, 3, OWNER, key, found).unwrap();
        let message = MessageText::decode_message(bytes).unwrap();
        let destination = message.masthead().data_fields.destination;
        assert_eq!(destination.map(StringValue::bytes), Some(OWNER.as_bytes()));
        let bytes = delivered(bytes, SERVICE);
        let message = MessageText::decode_message(&bytes).unwrap();
        let read = crate::keyboard::decode_message(&message, SERVICE).unwrap();
        let expected = domain::KeyEvent {
            released_resource: !pressed,
            current_status: 1,
            symbol: 0x41,
            unichar: 0x61,
            source_code: 38,
        };
        assert_eq!(read, Some(expected));
    }
}

// Without the notices about its reader the service must not say that it is ready.
#[test]
fn a_refused_rule_ends_the_opening() {
    let refused = |serial, error| {
        let fields = DataFields {
            serial_response: Some(serial),
            name_error: Some(StringValue::of_text(error)),
            ..DataFields::default()
        };
        let mut buffer = [0; 512];
        let kind = TypeMessage::Error;
        let flags = Flags::default();
        let writer = WriterMessage::new(&mut buffer, OrderBytes::Small, (kind, flags), 9, &fields);
        writer.unwrap().complete().unwrap().to_vec()
    };
    let read = |serial, error| {
        let bytes = refused(serial, error);
        let message = MessageText::decode_message(&bytes).unwrap();
        read_answer(&message, &mut None, &mut false)
    };
    let limits = "org.freedesktop.DBus.Error.LimitsExceeded";
    assert!(matches!(
        read(RULE_SERIAL, limits),
        Err(ErrorOwnMonitor::RuleRefused)
    ));
    // nobody has the name of the reader yet, which is not a failure
    assert!(read(OWNER_SERIAL, "org.freedesktop.DBus.Error.NameHasNoOwner").is_ok());
    // but an answer that says nothing would leave the reader without keys
    assert!(matches!(
        read(OWNER_SERIAL, limits),
        Err(ErrorOwnMonitor::ReaderUnknown)
    ));
}
