//! The event decoder and the channel do not reserve memory while working.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

#[path = "../../infrastructure_atspi/tests/common/mod.rs"]
mod common;

use std::hint::black_box;

use common::{EventValue, signal_event};
use ffi_linux::{AllocatorCounter, count_reservations};
use infrastructure_atspi::event_channel::create_channel_events;
use infrastructure_atspi::input_event::decode_event;
use infrastructure_dbus::{Amount, MessageText, OrderBytes};

#[global_allocator]
static ALLOCATOR: AllocatorCounter = AllocatorCounter;

#[test]
fn decode_and_traverse_event_without_allocation() {
    for order in [OrderBytes::Small, OrderBytes::Large] {
        let suffixed = EventValue {
            detail: "focused:system",
            properties: &[("Name", "Aceptar")],
            ..EventValue::default()
        };
        let bytes = signal_event(order, &suffixed);
        let (outcome, reservations) = count_reservations(|| {
            let correspondence = MessageText::decode_message(black_box(&bytes))?;
            let input_event = decode_event(&correspondence).map_err(|_| "no decodifica")?;
            let mut properties = 0;
            for input_entry in input_event.properties() {
                input_entry.map_err(|_| "propiedad inválida")?;
                properties += 1;
            }
            let object_name = input_event.property("Name").map_err(|_| "nombre")?;
            let accessible_object = input_event.accessible_object.sender.len()
                + input_event.accessible_object.file_path.len();
            Ok::<_, Box<dyn std::error::Error>>((
                properties,
                matches!(object_name, Some(Amount::StringValue(_))),
                accessible_object,
                input_event.operating_system,
            ))
        });
        let (properties, there_is_name, accessible_object, operating_system) = outcome.unwrap();
        assert_eq!(properties, 1);
        assert!(there_is_name && operating_system && accessible_object > 0);
        assert_eq!(reservations, 0, "el decodificador reservó memoria");
    }
}

#[test]
fn publishing_channel_event_does_not_reserve() {
    let (mut emitter, mut receiver) = create_channel_events(4).unwrap();
    let bytes = signal_event(OrderBytes::Small, &EventValue::default());
    let correspondence = MessageText::decode_message(&bytes).unwrap();
    // The first unpark may prepare the thread; it is warmed up outside the measurement.
    emitter.publish_value(&correspondence);
    assert!(receiver.receive().is_some());
    let ((), reservations) = count_reservations(|| {
        for _ in 0..3 {
            emitter.publish_value(black_box(&correspondence));
        }
    });
    assert_eq!(reservations, 0, "publicar reservó memoria");
    let mut arrived = 0;
    while receiver.receive().is_some() {
        arrived += 1;
    }
    assert_eq!(arrived, 3);
}
