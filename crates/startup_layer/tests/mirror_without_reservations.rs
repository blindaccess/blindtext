//! Applying events and signals from the cache to the mirror does not reserve memory if the texts
//! fit where they were (f06: the arena is the only allowed reservation, and only for new texts that
//! are longer).

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

#[path = "../../infrastructure_atspi/tests/common/mirror_messages.rs"]
mod armed;

use accessible_mirror::{Effect, LimitsMirror, Mirror};
use infrastructure_atspi::mirror_feed::MirrorFeed;
use std::hint::black_box;

use armed::{BUS, EntryRecord, EventTest, ROOT, ValueEvent};
use ffi_linux::{AllocatorCounter, count_reservations};
use infrastructure_atspi::cache::ItemsCache;
use infrastructure_dbus::MessageText;

#[global_allocator]
static ALLOCATOR: AllocatorCounter = AllocatorCounter;

fn mirror_loaded() -> Mirror {
    let mut mirror = Mirror::new(LimitsMirror {
        applications: 2,
        objects_per_application: 64,
        bytes_arena: 64 * 1024,
    })
    .unwrap();
    mirror.register_application(BUS).unwrap();
    let mut window_frame = EntryRecord::new("/marco", ROOT);
    window_frame.children = 1;
    let mut button = EntryRecord::new("/boton", "/marco");
    button.object_name = "Aceptar y continuar";
    button.details = "descripcion larga";
    let correspondence = armed::items(&[window_frame, button], false);
    let correspondence = MessageText::decode_message(&correspondence).unwrap();
    mirror
        .load_items(BUS, ItemsCache::from_message(&correspondence).unwrap())
        .unwrap();
    mirror
}

#[test]
fn applying_known_events_does_not_reserve() {
    let mut mirror = mirror_loaded();
    let current_status = |detail, active_state: i32| {
        armed::input_event(
            &EventTest::accessible_object("/boton", "Object", "StateChanged", detail)
                .with(active_state, ValueEvent::Integer(0)),
        )
    };
    let property = |detail, input_value| {
        armed::input_event(
            &EventTest::accessible_object("/boton", "Object", "PropertyChange", detail)
                .with(0, input_value),
        )
    };
    let children = |detail| {
        armed::input_event(
            &EventTest::accessible_object("/marco", "Object", "ChildrenChanged", detail)
                .with(0, ValueEvent::Reference(BUS, "/boton")),
        )
    };
    let messages_of_test = [
        current_status("focused", 1),
        current_status("focused", 0),
        current_status("defunct", 0),
        current_status("estado-del-futuro", 1),
        property("accessible-name", ValueEvent::TextContent("Cancelar")),
        property("accessible-description", ValueEvent::TextContent("")),
        property("accessible-role", ValueEvent::Natural(42)),
        property("accessible-parent", ValueEvent::Reference(BUS, "/marco")),
        property("accessible-name", ValueEvent::Integer(1)),
        children("add"),
        armed::input_event(&EventTest::accessible_object(
            "/boton",
            "Object",
            "AttributesChanged",
            "",
        )),
        armed::input_event(&EventTest::accessible_object(
            "/boton",
            "Object",
            "TextChanged",
            "insert",
        )),
        armed::input_event(&EventTest::accessible_object(
            "/desconocido",
            "Object",
            "StateChanged",
            "focused",
        )),
        armed::listing(BUS),
    ];
    let (effects, reservations) = count_reservations(|| {
        let mut effects = [Effect::Ignored; 14];
        for (effect, bytes) in effects.iter_mut().zip(&messages_of_test) {
            let correspondence = MessageText::decode_message(black_box(bytes)).unwrap();
            *effect = mirror.apply_message(&correspondence);
        }
        effects
    });
    assert_eq!(reservations, 0, "aplicar un evento reservó memoria");
    assert!(matches!(effects[0], Effect::Updated(_)));
    assert!(matches!(effects[3], Effect::Stale(_)));
    assert!(matches!(effects[8], Effect::Stale(_)));
    assert_eq!(effects[12], Effect::ObjectUnknown);
    assert_eq!(effects[13], Effect::CacheList);
}

#[test]
fn accessible_add_remove_does_not_allocate() {
    let mut mirror = mirror_loaded();
    let mut button = EntryRecord::new("/boton", "/marco");
    button.object_name = "Aceptar";
    let add_to_end = armed::add_to_end(&button);
    let remove_from = armed::remove_from(BUS, "/boton");
    let (effects, reservations) = count_reservations(|| {
        let a = mirror.apply_message(&MessageText::decode_message(black_box(&add_to_end)).unwrap());
        let q =
            mirror.apply_message(&MessageText::decode_message(black_box(&remove_from)).unwrap());
        (a, q)
    });
    assert_eq!(reservations, 0, "las señales del caché reservaron memoria");
    assert!(matches!(effects.0, Effect::Updated(_)));
    assert!(matches!(effects.1, Effect::DestroyedObject(_)));
}

#[test]
fn new_object_in_free_slot_reserves_only_arena() {
    let mut mirror = mirror_loaded();
    let mut new_item = EntryRecord::new("/nuevo", "/marco");
    new_item.object_name = "texto nuevo";
    let add_to_end = armed::add_to_end(&new_item);
    // The arena has already reserved 64 KiB: a new text fits without requesting memory.
    let (effect, reservations) = count_reservations(|| {
        mirror.apply_message(&MessageText::decode_message(black_box(&add_to_end)).unwrap())
    });
    assert_eq!(reservations, 0);
    assert!(matches!(effect, Effect::Updated(_)));
}
