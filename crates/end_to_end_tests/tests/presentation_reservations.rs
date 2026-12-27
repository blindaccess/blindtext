//! reserves of the presentation path of a focus: segments, phrase and continuation (f11.031).
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

use std::hint::black_box;

use domain::{
    AccessibleObject, Attributes, CAPACITY_SEGMENTS, ObjectId, Role, SegmentsPresentation, State,
    StateSet, TextFixed,
};
use ffi_linux::{AllocatorCounter, count_reservations};
use messages::language::SessionLanguage;
use messages::speak_focus::{
    CAPACITY_PHRASE_FOCUS, FocusParts, write_focus, write_focus_continuation,
};

#[global_allocator]
static ALLOCATOR: AllocatorCounter = AllocatorCounter;

#[test]
fn presentation_traversal_does_not_reserve() {
    let (_, control) = count_reservations(|| black_box(vec![0_u8; 4096]));
    assert!(control > 0, "el contador no detectó la reserva de control");

    // long multibyte name and all valid states: the worst case of the presentation
    let object_name = "Ñandú pingüino ".repeat(10);
    let details = "descripción larga con tildes y eñes ".repeat(4);
    let id = ObjectId::new_item(1).unwrap();
    let mut states = StateSet::default();
    for input_value in 0..64 {
        if let Some(current_status) = State::from_value(input_value) {
            states.insert_item(current_status);
        }
    }
    let accessible_object = AccessibleObject {
        id,
        role: Role::ElementOfList,
        states,
        object_name: Some(object_name.as_str()),
        details: Some(details.as_str()),
        parent_node: None,
        amount_children: Some(0),
        size_of_group: Some(10),
        index_in_parent: Some(2),
        attributes: Attributes::default(),
    };
    for language in [SessionLanguage::Spanish, SessionLanguage::English] {
        assert_no_reservations(accessible_object, language);
    }
}

fn assert_no_reservations(object: AccessibleObject<'_>, language: SessionLanguage) {
    let ancestor_nodes = [object.id];
    let mut phrase = TextFixed::<CAPACITY_PHRASE_FOCUS>::new_item();

    let ((project_data, written_items), reservations) = count_reservations(|| {
        let segment_collection =
            SegmentsPresentation::<CAPACITY_SEGMENTS>::populate(black_box(&ancestor_nodes), object);
        phrase.clear();
        write_focus(&mut phrase, object.object_name, object.role, language).unwrap();
        let mut continuation = TextFixed::<CAPACITY_PHRASE_FOCUS>::new_item();
        write_focus_continuation(
            &mut continuation,
            &segment_collection,
            object,
            FocusParts::default(),
            language,
        )
        .unwrap();
        (segment_collection.len(), continuation.len())
    });
    assert!(
        project_data > 0 && written_items > 0,
        "el recorrido no escribió texto"
    );
    assert!(
        !phrase.as_str().is_empty(),
        "la frase del primer tiempo quedó vacía"
    );
    assert_eq!(
        reservations, 0,
        "el recorrido de presentación reservó {reservations} veces"
    );
}
