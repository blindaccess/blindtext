//! event channel between the loop and the consumer: filters, copies and counts what does not fit.

#![allow(clippy::unwrap_used)]

mod common;

use std::time::{Duration, Instant};

use common::{EventValue, signal_event};
use infrastructure_atspi::atspi_event::{AtspiEvent, decode_event};
use infrastructure_atspi::event_channel::create_channel_events;
use infrastructure_dbus::{MessageText, OrderBytes};

#[test]
fn event_is_forwarded_intact_and_decoded_by_peer() {
    let (mut emitter, mut receiver) = create_channel_events(4).unwrap();
    let bytes = signal_event(OrderBytes::Small, &EventValue::default());
    emitter.publish_value(&MessageText::decode_message(&bytes).unwrap());
    let raw_bytes = receiver.receive().unwrap();
    let event = decode_event(&raw_bytes.correspondence().unwrap()).unwrap();
    assert_eq!(event.detail, "focused");
    assert!(receiver.receive().is_none());
    assert_eq!((receiver.incoming(), receiver.discarded_items()), (1, 0));
}

#[test]
fn non_event_signals_are_ignored() {
    let (mut emitter, mut receiver) = create_channel_events(4).unwrap();
    let unrelated_entry = EventValue {
        interface: "org.freedesktop.DBus",
        ..EventValue::default()
    };
    let bytes = signal_event(OrderBytes::Small, &unrelated_entry);
    emitter.publish_value(&MessageText::decode_message(&bytes).unwrap());
    assert!(receiver.receive().is_none());
    assert_eq!(receiver.incoming(), 0);
}

#[test]
fn cache_signals_and_owner_change_are_forwarded() {
    let (mut emitter, mut receiver) = create_channel_events(4).unwrap();
    let cache = EventValue {
        interface: "org.a11y.atspi.Cache",
        member: "Ready",
        ..EventValue::default()
    };
    let possessor = EventValue {
        interface: "org.freedesktop.DBus",
        member: "NameOwnerChanged",
        ..EventValue::default()
    };
    let other_of_bus = EventValue {
        interface: "org.freedesktop.DBus",
        member: "NameAcquired",
        ..EventValue::default()
    };
    for event in [&cache, &possessor, &other_of_bus] {
        let bytes = signal_event(OrderBytes::Small, event);
        emitter.publish_value(&MessageText::decode_message(&bytes).unwrap());
    }
    for expected in [&cache, &possessor] {
        let raw_bytes = receiver.receive().unwrap();
        let message = raw_bytes.correspondence().unwrap();
        let data_fields = &message.masthead().data_fields;
        let names = [data_fields.interface, data_fields.member];
        assert_eq!(
            names.map(|name| name.unwrap().bytes()),
            [expected.interface, expected.member].map(str::as_bytes)
        );
    }
    assert!(
        receiver.receive().is_none(),
        "NameAcquired no le sirve a nadie"
    );
    assert_eq!(receiver.incoming(), 2);
}

#[test]
fn full_ring_preserves_latest_focus_and_counts_replacements() {
    let (mut emitter, mut receiver) = create_channel_events(2).unwrap();
    for path in ["/1", "/2", "/3", "/4", "/5"] {
        let event = EventValue {
            path: path.as_bytes(),
            ..EventValue::default()
        };
        let bytes = signal_event(OrderBytes::Small, &event);
        emitter.publish_value(&MessageText::decode_message(&bytes).unwrap());
    }
    let mut arrived = Vec::new();
    while let Some(event) = receiver.receive() {
        let correspondence = event.correspondence().unwrap();
        let focus = decode_event(&correspondence).unwrap();
        arrived.push(focus.accessible_object.path.to_owned());
    }
    // the last one is the focus now, whatever was lost before
    assert_eq!(arrived, ["/1", "/2", "/5"]);
    assert_eq!((receiver.incoming(), receiver.discarded_items()), (5, 2));
}

#[test]
fn event_larger_than_slot_is_discarded() {
    let (mut emitter, mut receiver) = create_channel_events(2).unwrap();
    let length = "a".repeat(5000);
    let enormous = EventValue {
        detail: "add",
        member: "ChildrenChanged",
        properties: &[("Name", length.as_str())],
        ..EventValue::default()
    };
    // the test build reserves 2 KiB: it is built by hand with more room
    let bytes = signal_large(&enormous);
    emitter.publish_value(&MessageText::decode_message(&bytes).unwrap());
    assert!(receiver.receive().is_none());
    assert_eq!((receiver.incoming(), receiver.discarded_items()), (1, 1));
}

// Publish one large event and check what the consumer receives.
fn check_delivery(event: &EventValue<'_>, check: impl FnOnce(&AtspiEvent<'_>)) {
    let (mut emitter, mut receiver) = create_channel_events(2).unwrap();
    let bytes = signal_large(event);
    let original = MessageText::decode_message(&bytes).unwrap();
    emitter.publish_value(&original);
    let delivered = receiver.receive().unwrap();
    let message = delivered.correspondence().unwrap();
    let shortened = decode_event(&message).unwrap();
    let source = decode_event(&original).unwrap();
    assert_eq!(shortened.accessible_object, source.accessible_object);
    assert_eq!(
        (shortened.class_kind, shortened.value_type, shortened.detail),
        (source.class_kind, source.value_type, source.detail)
    );
    assert_eq!((shortened.data1, shortened.data2), (1, 0));
    assert_eq!((receiver.incoming(), receiver.discarded_items()), (1, 0));
    check(&shortened);
}

// An editor that replaces hundreds of lines at once is not a lost event.
#[test]
fn long_text_change_keeps_its_two_ends() {
    let text = format!("first{}last", "ñ".repeat(4000));
    for (member, detail) in [("TextChanged", "insert"), ("Announcement", "")] {
        let event = EventValue {
            member,
            detail,
            text: Some(&text),
            ..EventValue::default()
        };
        check_delivery(&event, |shortened| {
            let kept = shortened.text_of_value().unwrap();
            assert!(kept.starts_with("firstñ") && kept.ends_with("ñlast"));
            assert_eq!(kept.matches('\n').count(), 1);
            assert!((3500..=3584).contains(&kept.len()), "{}", kept.len());
        });
    }
}

#[test]
fn short_text_with_huge_properties_stays_whole() {
    let name = "a".repeat(5000);
    for (member, detail) in [
        ("TextChanged", "insert"),
        ("PropertyChange", "accessible-name"),
    ] {
        let event = EventValue {
            member,
            detail,
            text: Some("whole"),
            properties: &[("Name", name.as_str())],
            ..EventValue::default()
        };
        check_delivery(&event, |shortened| {
            assert_eq!(shortened.text_of_value(), Some("whole"));
        });
    }
}

// A cut name would be a false one, so the consumer has to ask for it.
#[test]
fn long_property_arrives_without_its_value() {
    let name = "a".repeat(5000);
    let event = EventValue {
        member: "PropertyChange",
        detail: "accessible-name",
        text: Some(&name),
        ..EventValue::default()
    };
    check_delivery(&event, |shortened| {
        assert_eq!(shortened.text_of_value(), None);
    });
}

#[test]
fn focus_with_huge_properties_preserves_reference() {
    let (mut emitter, mut receiver) = create_channel_events(2).unwrap();
    let length = "a".repeat(5000);
    let enormous = EventValue {
        properties: &[("Name", length.as_str())],
        ..EventValue::default()
    };
    let bytes = signal_large(&enormous);
    let original = MessageText::decode_message(&bytes).unwrap();
    emitter.publish_value(&original);
    let delivered_value = receiver.receive().unwrap();
    let summarized = delivered_value.correspondence().unwrap();
    let navigation_target = decode_event(&summarized).unwrap();
    assert_eq!(
        navigation_target.accessible_object,
        decode_event(&original).unwrap().accessible_object
    );
    assert_eq!(
        (
            navigation_target.value_type,
            navigation_target.detail,
            navigation_target.data1
        ),
        ("StateChanged", "focused", 1)
    );
    assert_eq!((receiver.incoming(), receiver.discarded_items()), (1, 0));
}

#[test]
fn wait_returns_when_another_thread_sends_an_event() {
    let (mut emitter, mut receiver) = create_channel_events(2).unwrap();
    let bytes = signal_event(OrderBytes::Small, &EventValue::default());
    let (go, going) = std::sync::mpsc::channel();
    let (tell_end, end) = std::sync::mpsc::channel();
    let threadlet = std::thread::spawn(move || {
        going.recv().unwrap();
        std::thread::sleep(Duration::from_millis(50));
        emitter.publish_value(&MessageText::decode_message(&bytes).unwrap());
        // the end of the emitter wakes the receiver too, so it stays until the event has come
        let _ = end.recv_timeout(Duration::from_secs(20));
    });
    // Nothing was there, so only the emitter ends the wait. An old permission ends one at once.
    assert!(receiver.receive().is_none());
    std::thread::park_timeout(Duration::ZERO);
    let startup_state = Instant::now();
    let upper_bound = startup_state + Duration::from_secs(5);
    go.send(()).unwrap();
    loop {
        receiver.wait_until_ready(upper_bound);
        if receiver.receive().is_some() {
            break;
        }
        assert!(Instant::now() < upper_bound, "el evento no llegó");
    }
    assert!(startup_state.elapsed() < Duration::from_secs(4));
    tell_end.send(()).unwrap();
    threadlet.join().unwrap();
}

fn signal_large(event: &EventValue<'_>) -> Vec<u8> {
    common::signal_event_with_place(OrderBytes::Small, event, 16 * 1024)
}
