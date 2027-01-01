//! the local mirror: cache load, cache signals and events applied without querying.

#![allow(clippy::unwrap_used)]

#[path = "common/mirror_messages.rs"]
mod armed;

use accessible_mirror::interfaces::Interface;
use accessible_mirror::{Effect, LimitsMirror, Mirror, Question, option_flags};
use armed::{BUS, EntryRecord, EventTest, ROOT, ValueEvent};
use domain::{ObjectId, Role, State, StateSet};
use infrastructure_atspi::cache::ItemsCache;
use infrastructure_atspi::mirror_feed::MirrorFeed;
use infrastructure_dbus::MessageText;

fn limits() -> LimitsMirror {
    LimitsMirror {
        applications: 4,
        objects_per_application: 64,
        bytes_arena: 64 * 1024,
    }
}

/// root, a frame with two children and a named button, already loaded.
fn mirror_loaded(former: bool) -> Mirror {
    let mut mirror = Mirror::new(limits()).unwrap();
    mirror.register_application(BUS).unwrap();
    let mut root = EntryRecord::new(ROOT, armed::NULL);
    root.bus_parent = "org.a11y.atspi.Registry";
    root.role = 75;
    root.children = 1;
    root.interfaces = &["org.a11y.atspi.Accessible", "org.a11y.atspi.Application"];
    let mut window_frame = EntryRecord::new("/marco", ROOT);
    window_frame.role = 23;
    window_frame.children = 2;
    window_frame.object_name = "ventana principal";
    let mut button = EntryRecord::new("/boton", "/marco");
    button.item_index = 0;
    button.object_name = "Aceptar";
    button.details = "acepta";
    button.interfaces = &["org.a11y.atspi.Accessible", "org.a11y.atspi.Action"];
    // focusable (11) and enabled (8)
    button.states = [(1 << 11) | (1 << 8), 0];
    let correspondence = armed::items(&[root, window_frame, button], former);
    let correspondence = MessageText::decode_message(&correspondence).unwrap();
    let summary = mirror
        .load_items(BUS, ItemsCache::from_message(&correspondence).unwrap())
        .unwrap();
    assert_eq!(
        (summary.imported, summary.malformed_state, summary.foreign),
        (3, 0, 0)
    );
    mirror
}

fn id(mirror: &Mirror, path: &str) -> ObjectId {
    mirror.id_of(BUS, path).unwrap()
}

fn apply(mirror: &mut Mirror, bytes: &[u8]) -> Effect {
    mirror.apply_message(&MessageText::decode_message(bytes).unwrap())
}

#[test]
fn text_format_reports_object_and_preserves_accessible_attributes() {
    let mut mirror = mirror_loaded(false);
    let button = id(&mirror, "/boton");
    mirror.edit(BUS, "/boton").unwrap().attributes(&[]);
    let change_event = armed::event_bytes(&EventTest::accessible_object(
        "/boton",
        "Object",
        "TextAttributesChanged",
        "",
    ));
    assert_eq!(
        apply(&mut mirror, &change_event),
        Effect::AttributesTextChanged(button)
    );
    assert!(
        !mirror
            .accessible_object(button)
            .unwrap()
            .obsolete(option_flags::OBSOLETE_ATTRIBUTES)
    );
}

#[test]
fn minimize_maximize_restore_update_only_the_selected_window() {
    let mut mirror = mirror_loaded(false);
    let window_frame = id(&mirror, "/marco");
    let button = id(&mirror, "/boton");
    for (value_type, reduced) in [
        ("Minimize", true),
        ("Maximize", false),
        ("Minimize", true),
        ("Restore", false),
    ] {
        let notice = armed::event_bytes(
            &EventTest::accessible_object("/marco", "Window", value_type, "")
                .with(0, ValueEvent::TextContent("ventana principal")),
        );
        assert_eq!(apply(&mut mirror, &notice), Effect::Updated(window_frame));
        let pane = mirror.accessible_object(window_frame).unwrap();
        assert_eq!(pane.states.includes(State::Minimized), reduced);
        assert_eq!(pane.object_name, Some("ventana principal"));
        assert!(
            !mirror
                .accessible_object(button)
                .unwrap()
                .states
                .includes(State::Minimized)
        );
    }
}

#[test]
fn changing_window_property_updates_its_name() {
    let mut mirror = mirror_loaded(false);
    let window_frame = id(&mirror, "/marco");
    let change_event =
        EventTest::accessible_object("/marco", "Window", "PropertyChange", "accessible-name")
            .with(0, ValueEvent::TextContent("Ventana renovada"));
    assert_eq!(
        apply(&mut mirror, &armed::event_bytes(&change_event)),
        Effect::Updated(window_frame)
    );
    assert_eq!(
        mirror.accessible_object(window_frame).unwrap().object_name,
        Some("Ventana renovada")
    );
}

#[test]
fn closing_window_marks_it_stale_in_mirror() {
    let mut mirror = mirror_loaded(false);
    let window_frame = id(&mirror, "/marco");
    let close_out = EventTest::accessible_object("/marco", "Window", "Close", "");
    assert_eq!(
        apply(&mut mirror, &armed::event_bytes(&close_out)),
        Effect::DestroyedObject(window_frame)
    );
    assert!(
        mirror
            .accessible_object(window_frame)
            .unwrap()
            .states
            .includes(State::Obsolete)
    );
}

#[test]
fn reparenting_window_changes_parent_and_invalidates_index() {
    let mut mirror = mirror_loaded(false);
    let window_frame = id(&mirror, "/marco");
    let change_event = EventTest::accessible_object("/marco", "Window", "Reparent", "")
        .with(0, ValueEvent::Reference(BUS, "/nuevo_padre"));
    assert_eq!(
        apply(&mut mirror, &armed::event_bytes(&change_event)),
        Effect::Updated(window_frame)
    );
    let view = mirror.accessible_object(window_frame).unwrap();
    assert_eq!(view.parent_node, mirror.id_of(BUS, "/nuevo_padre"));
    assert!(view.obsolete(option_flags::OBSOLETE_INDEX));

    let notice = EventTest::accessible_object("/marco", "Window", "Reparent", "");
    assert_eq!(
        apply(&mut mirror, &armed::event_bytes(&notice)),
        Effect::Stale(window_frame)
    );
    assert!(
        mirror
            .accessible_object(window_frame)
            .unwrap()
            .obsolete(option_flags::OBSOLETE_PARENT)
    );
}

#[test]
fn changing_document_attributes_invalidates_only_its_attributes() {
    let mut mirror = mirror_loaded(false);
    let document_value = id(&mirror, "/marco");
    let control = id(&mirror, "/boton");
    mirror.edit(BUS, "/marco").unwrap().attributes(&[]);
    mirror.edit(BUS, "/boton").unwrap().attributes(&[]);
    let change_event = EventTest::accessible_object("/marco", "Document", "AttributesChanged", "");
    assert_eq!(
        apply(&mut mirror, &armed::event_bytes(&change_event)),
        Effect::Stale(document_value)
    );
    let view = mirror.accessible_object(document_value).unwrap();
    assert_eq!(view.object_name, Some("ventana principal"));
    assert!(view.obsolete(option_flags::OBSOLETE_ATTRIBUTES));
    assert!(
        !mirror
            .accessible_object(control)
            .unwrap()
            .obsolete(option_flags::OBSOLETE_ATTRIBUTES)
    );
}

#[test]
fn content_change_preserves_handle_and_reload_requests_renewal() {
    for (value_type, reload) in [("ContentChanged", false), ("Reload", true)] {
        let mut mirror = mirror_loaded(false);
        let document_value = id(&mirror, "/marco");
        let root = id(&mirror, ROOT);
        mirror.edit(BUS, "/marco").unwrap().attributes(&[]);
        let change_event = EventTest::accessible_object("/marco", "Document", value_type, "");
        assert_eq!(
            apply(&mut mirror, &armed::event_bytes(&change_event)),
            Effect::Stale(document_value)
        );
        let view = mirror.accessible_object(document_value).unwrap();
        assert_eq!(view.amount_children, None);
        assert!(view.obsolete(option_flags::OBSOLETE_CHILDREN));
        assert_eq!(view.obsolete(option_flags::OBSOLETE_ATTRIBUTES), reload);
        assert_eq!(
            view.as_domain().object_name,
            (!reload).then_some("ventana principal")
        );
        assert_eq!(view.parent_node, Some(root));
        assert_eq!(
            mirror.accessible_object(root).unwrap().amount_children,
            Some(1)
        );
    }
}

#[test]
fn ending_or_cancelling_load_only_clears_document_busy_state() {
    for value_type in ["LoadComplete", "LoadStopped"] {
        let mut mirror = mirror_loaded(false);
        let states = StateSet::from_bits((1 << State::Busy as u8) | (1 << State::Visible as u8));
        for path in ["/marco", "/boton"] {
            mirror.edit(BUS, path).unwrap().states(states);
        }
        let document_value = id(&mirror, "/marco");
        let change_event = EventTest::accessible_object("/marco", "Document", value_type, "");
        assert_eq!(
            apply(&mut mirror, &armed::event_bytes(&change_event)),
            Effect::Updated(document_value)
        );
        let view = mirror.accessible_object(document_value).unwrap();
        assert!(!view.states.includes(State::Busy));
        assert!(view.states.includes(State::Visible));
        assert_eq!(
            mirror
                .accessible_object(id(&mirror, "/boton"))
                .unwrap()
                .states,
            states
        );
    }
}

#[test]
fn confirmed_marker_focus_preserves_its_states() {
    let mut mirror = mirror_loaded(false);
    let path = "/todavia_sin_ficha";
    let states = StateSet::from_bits(1_u64 << State::Focused as u8);
    assert!(mirror.plan_query(BUS, path, true).states);
    mirror.edit(BUS, path).unwrap().states(states);
    let plan = mirror.plan_query(BUS, path, true);
    assert!(plan.index_card);
    assert!(!plan.states);
}

#[test]
fn load_preserves_role_states_text_parent_index_and_interfaces() {
    for former in [false, true] {
        let mirror = mirror_loaded(former);
        let button = mirror.accessible_object(id(&mirror, "/boton")).unwrap();
        assert_eq!(button.object_name, Some("Aceptar"));
        assert_eq!(button.details, Some("acepta"));
        assert_eq!(button.parent_node, Some(id(&mirror, "/marco")));
        assert!(button.states.includes(State::Focusable));
        assert!(button.states.includes(State::EnabledState));
        assert!(!button.states.includes(State::Focused));
        assert!(button.interfaces.has(Interface::Action));
        assert!(!button.interfaces.has(Interface::Text));
        // the old signature does not carry the index
        assert_eq!(button.index_in_parent, if former { None } else { Some(0) });
        let window_frame = mirror.accessible_object(id(&mirror, "/marco")).unwrap();
        assert_eq!(window_frame.role, Role::Pane);
        assert_eq!(window_frame.amount_children, Some(2));
        assert_eq!(window_frame.parent_node, Some(id(&mirror, ROOT)));
        // attributes and relations have not been requested yet
        assert!(button.obsolete(option_flags::OBSOLETE_ATTRIBUTES));
        assert!(!button.obsolete(option_flags::OBSOLETE_NAME));
        assert!(!button.with_data_obsolete() || button.obsolete(option_flags::OBSOLETE_RELATIONS));
    }
}

#[test]
fn parent_named_before_arrival_keeps_its_identifier() {
    let mut mirror = Mirror::new(limits()).unwrap();
    mirror.register_application(BUS).unwrap();
    // the child arrives before the parent
    let child = EntryRecord::new("/hijo", "/padre");
    let correspondence = armed::items(&[child], false);
    let correspondence = MessageText::decode_message(&correspondence).unwrap();
    mirror
        .load_items(BUS, ItemsCache::from_message(&correspondence).unwrap())
        .unwrap();
    let id_parent = id(&mirror, "/padre");
    assert!(
        mirror.accessible_object(id_parent).is_none(),
        "solo se conoce su ruta"
    );
    assert_eq!(
        mirror
            .accessible_object(id(&mirror, "/hijo"))
            .unwrap()
            .parent_node,
        Some(id_parent)
    );
    let mut parent_node = EntryRecord::new("/padre", ROOT);
    parent_node.object_name = "padre";
    let effect = apply(&mut mirror, &armed::add_to_end(&parent_node));
    assert_eq!(effect, Effect::Updated(id_parent));
    assert_eq!(id(&mirror, "/padre"), id_parent);
    assert_eq!(
        mirror.accessible_object(id_parent).unwrap().object_name,
        Some("padre")
    );
}

#[test]
fn objects_from_other_bus_are_excluded_from_table() {
    let mut mirror = Mirror::new(limits()).unwrap();
    mirror.register_application(BUS).unwrap();
    let mut unrelated = EntryRecord::new("/ajeno", ROOT);
    unrelated.bus = ":1.99";
    let own = EntryRecord::new("/propio", ROOT);
    let correspondence = armed::items(&[unrelated, own], false);
    let correspondence = MessageText::decode_message(&correspondence).unwrap();
    let summary = mirror
        .load_items(BUS, ItemsCache::from_message(&correspondence).unwrap())
        .unwrap();
    assert_eq!((summary.imported, summary.foreign), (1, 1));
    assert!(mirror.id_of(":1.99", "/ajeno").is_none());
}

#[test]
fn add_and_remove_accessible_update_mirror() {
    let mut mirror = mirror_loaded(false);
    let mut new_item = EntryRecord::new("/etiqueta", "/marco");
    new_item.object_name = "texto";
    let effect = apply(&mut mirror, &armed::add_to_end(&new_item));
    let id_new = id(&mirror, "/etiqueta");
    assert_eq!(effect, Effect::Updated(id_new));
    assert_eq!(
        mirror.accessible_object(id_new).unwrap().object_name,
        Some("texto")
    );
    // a signal of another form is not one that takes an object away
    for signature in [&b"(so)i"[..], b"(soi)"] {
        let other = armed::remove_with(signature, BUS, "/etiqueta");
        assert_eq!(apply(&mut mirror, &other), Effect::Ignored);
        assert_eq!(mirror.id_of(BUS, "/etiqueta"), Some(id_new));
    }
    let effect = apply(&mut mirror, &armed::remove_from(BUS, "/etiqueta"));
    assert_eq!(effect, Effect::DestroyedObject(id_new));
    assert!(mirror.accessible_object(id_new).is_none());
    assert!(mirror.id_of(BUS, "/etiqueta").is_none());
    assert_eq!(
        apply(&mut mirror, &armed::remove_from(BUS, "/etiqueta")),
        Effect::ObjectUnknown
    );
    assert_eq!(apply(&mut mirror, &armed::listing(BUS)), Effect::CacheList);
    let unrelated_entry = EntryRecord {
        bus: ":1.77",
        ..EntryRecord::new("/x", ROOT)
    };
    assert_eq!(
        apply(&mut mirror, &armed::add_to_end(&unrelated_entry)),
        Effect::ApplicationUnknown
    );
}

fn event_state(path: &str, detail: &str, active_state: bool) -> Vec<u8> {
    armed::event_bytes(
        &EventTest::accessible_object(path, "Object", "StateChanged", detail)
            .with(i32::from(active_state), ValueEvent::Integer(0)),
    )
}

#[test]
fn state_changed_sets_and_clears_bits_without_querying() {
    let mut mirror = mirror_loaded(false);
    let button = id(&mirror, "/boton");
    let effect = apply(&mut mirror, &event_state("/boton", "focused", true));
    assert_eq!(effect, Effect::Updated(button));
    assert!(
        mirror
            .accessible_object(button)
            .unwrap()
            .states
            .includes(State::Focused)
    );
    apply(&mut mirror, &event_state("/boton", "focused", false));
    let view = mirror.accessible_object(button).unwrap();
    assert!(!view.states.includes(State::Focused));
    assert!(
        view.states.includes(State::Focusable),
        "los demás bits quedan"
    );
    // a state this version does not know leaves the datum stale and does not touch bits
    let before = view.states;
    let effect = apply(
        &mut mirror,
        &event_state("/boton", "estado-del-futuro", true),
    );
    assert_eq!(effect, Effect::Stale(button));
    let view = mirror.accessible_object(button).unwrap();
    assert!(view.obsolete(option_flags::OBSOLETE_STATES));
    assert_eq!(view.states, before);
}

// An event that comes while an object is asked is newer than the answer, whatever the order.
#[test]
fn an_answer_does_not_undo_a_newer_event() {
    let checked = 1_u64 << State::Marked as u32;
    let mut mirror = mirror_loaded(false);
    let button = id(&mirror, "/boton");
    let old = mirror.accessible_object(button).unwrap().states;
    let answer = |mirror: &mut Mirror, question| {
        let mut editor = mirror.edit(BUS, "/boton").unwrap().of_question(question);
        editor.index_card("Aceptar", "acepta", 0, Some((BUS, "/marco")));
        editor.states(old)
    };
    let first = ask(&mut mirror, "/boton");
    apply(&mut mirror, &event_state("/boton", "checked", true));
    let renamed =
        EventTest::accessible_object("/boton", "Object", "PropertyChange", "accessible-name");
    apply(
        &mut mirror,
        &armed::event_bytes(&renamed.with(0, ValueEvent::TextContent("Listo"))),
    );
    // another question about the same object does not forget what came after the first
    let second = ask(&mut mirror, "/boton");
    assert_eq!(answer(&mut mirror, first).bits(), old.bits() | checked);
    let view = mirror.accessible_object(button).unwrap();
    assert_eq!(view.object_name, Some("Listo"));
    assert_eq!(view.details, Some("acepta"));
    // the next answer is newer than that event
    assert_eq!(answer(&mut mirror, second), old);
    let view = mirror.accessible_object(button).unwrap();
    assert_eq!(view.object_name, Some("Aceptar"));
}

// Number a question about an object and send it.
fn ask(mirror: &mut Mirror, path: &str) -> Question {
    let question = mirror.new_question();
    mirror.expect_answers(question, BUS, path);
    question
}

// The role that comes after its change is asked again, and the object can be read meanwhile.
#[test]
fn a_role_that_changes_while_it_is_asked_stays_old() {
    let mut mirror = mirror_loaded(false);
    let change =
        EventTest::accessible_object("/boton", "Object", "PropertyChange", "accessible-role");
    let first = ask(&mut mirror, "/boton");
    apply(&mut mirror, &armed::event_bytes(&change));
    mirror
        .edit(BUS, "/boton")
        .unwrap()
        .of_question(first)
        .role(43);
    assert!(mirror.plan_query(BUS, "/boton", false).role);
    let second = ask(&mut mirror, "/boton");
    mirror
        .edit(BUS, "/boton")
        .unwrap()
        .of_question(second)
        .role(40);
    let view = mirror.accessible_object(id(&mirror, "/boton")).unwrap();
    assert!(!view.obsolete(option_flags::OBSOLETE_ROLE));
    assert_eq!(view.role, Role::FieldOfPassword);
}

// An index that was asked before another sibling came does not say the place of the object now.
#[test]
fn an_index_is_as_old_as_its_question() {
    let mut mirror = mirror_loaded(false);
    let question = ask(&mut mirror, "/boton");
    let addition = EventTest::accessible_object("/marco", "Object", "ChildrenChanged", "add")
        .with(0, ValueEvent::Reference(BUS, "/nuevo"));
    apply(&mut mirror, &armed::event_bytes(&addition));
    let answer = |mirror: &mut Mirror, question, index| {
        let editor = mirror.edit(BUS, "/boton").unwrap();
        editor.of_question(question).item_index(index);
        mirror.plan_query(BUS, "/boton", false).item_index
    };
    assert!(answer(&mut mirror, question, 0));
    let question = ask(&mut mirror, "/boton");
    assert!(!answer(&mut mirror, question, 1));
}

// The first question about an object already keeps its changes, before any answer comes.
#[test]
fn a_new_object_keeps_the_changes_that_come_before_its_card() {
    let mut mirror = mirror_loaded(false);
    let question = ask(&mut mirror, "/casilla");
    let effect = apply(&mut mirror, &event_state("/casilla", "checked", true));
    assert_eq!(effect, Effect::ObjectUnknown);
    let editor = mirror.edit(BUS, "/casilla").unwrap();
    let mut editor = editor.of_question(question);
    editor.states(StateSet::from_bits(1 << State::Focused as u32));
    editor.role(7);
    editor.index_card("Recordar", "", 0, Some((BUS, "/marco")));
    editor.interfaces(accessible_mirror::interfaces::Interfaces::default());
    let view = mirror.accessible_object(id(&mirror, "/casilla")).unwrap();
    assert!(view.states.includes(State::Marked));
    assert!(view.states.includes(State::Focused));
    assert_eq!(view.object_name, Some("Recordar"));
}

#[test]
fn defunct_marks_object_as_destroyed() {
    let mut mirror = mirror_loaded(false);
    let button = id(&mirror, "/boton");
    let effect = apply(&mut mirror, &event_state("/boton", "defunct", true));
    assert_eq!(effect, Effect::DestroyedObject(button));
    let view = mirror.accessible_object(button).unwrap();
    assert!(view.defunct());
    assert!(view.states.includes(State::Obsolete));
    // window:destroy also marks it
    let window_frame = id(&mirror, "/marco");
    let destroy_value = armed::event_bytes(&EventTest::accessible_object(
        "/marco", "Window", "Destroy", "",
    ));
    assert_eq!(
        apply(&mut mirror, &destroy_value),
        Effect::DestroyedObject(window_frame)
    );
    assert!(mirror.accessible_object(window_frame).unwrap().defunct());
}

#[test]
fn property_change_updates_name_description_and_parent() {
    let mut mirror = mirror_loaded(false);
    let button = id(&mirror, "/boton");
    let change_value = |detail, value| {
        armed::event_bytes(
            &EventTest::accessible_object("/boton", "Object", "PropertyChange", detail)
                .with(0, value),
        )
    };
    let effect = apply(
        &mut mirror,
        &change_value(
            "accessible-name",
            ValueEvent::TextContent("Cancelar con un nombre bastante más largo"),
        ),
    );
    assert_eq!(effect, Effect::Updated(button));
    assert_eq!(
        mirror.accessible_object(button).unwrap().object_name,
        Some("Cancelar con un nombre bastante más largo")
    );
    apply(
        &mut mirror,
        &change_value("accessible-description", ValueEvent::TextContent("")),
    );
    assert_eq!(mirror.accessible_object(button).unwrap().details, Some(""));
    let root = id(&mirror, ROOT);
    let effect = apply(
        &mut mirror,
        &change_value("accessible-parent", ValueEvent::Reference(BUS, ROOT)),
    );
    assert_eq!(effect, Effect::Updated(button));
    assert_eq!(
        mirror.accessible_object(button).unwrap().parent_node,
        Some(root)
    );
    // a property that the mirror does not keep changes nothing
    assert_eq!(
        apply(
            &mut mirror,
            &change_value("accessible-value", ValueEvent::Integer(3))
        ),
        Effect::Ignored
    );
}

#[test]
fn property_change_requests_role_via_atspi() {
    let mut mirror = mirror_loaded(false);
    let button = id(&mirror, "/boton");
    let change_value = |detail, value| {
        armed::event_bytes(
            &EventTest::accessible_object("/boton", "Object", "PropertyChange", detail)
                .with(0, value),
        )
    };
    for role in [ValueEvent::Natural(42), ValueEvent::Integer(44)] {
        assert_eq!(
            apply(&mut mirror, &change_value("accessible-role", role)),
            Effect::Stale(button)
        );
        assert!(mirror.plan_query(BUS, "/boton", true).role);
        assert_eq!(
            mirror.accessible_object(button).unwrap().as_domain().role,
            Role::Invalid
        );
    }
}

#[test]
fn wrong_property_change_type_marks_only_missing_data_stale() {
    let mut mirror = mirror_loaded(false);
    let button = id(&mirror, "/boton");
    let twisted_shape = |detail, value| {
        armed::event_bytes(
            &EventTest::accessible_object("/boton", "Object", "PropertyChange", detail)
                .with(0, value),
        )
    };
    let effect = apply(
        &mut mirror,
        &twisted_shape("accessible-name", ValueEvent::Integer(5)),
    );
    assert_eq!(effect, Effect::Stale(button));
    let view = mirror.accessible_object(button).unwrap();
    assert!(view.obsolete(option_flags::OBSOLETE_NAME));
    // the domain does not receive an old name as if it were true
    assert_eq!(view.as_domain().object_name, None);
    assert_eq!(view.as_domain().details, Some("acepta"));
    let effect = apply(
        &mut mirror,
        &twisted_shape("accessible-role", ValueEvent::TextContent("x")),
    );
    assert_eq!(effect, Effect::Stale(button));
    assert!(
        mirror
            .accessible_object(button)
            .unwrap()
            .obsolete(option_flags::OBSOLETE_ROLE)
    );
    let effect = apply(
        &mut mirror,
        &twisted_shape("accessible-parent", ValueEvent::Integer(1)),
    );
    assert_eq!(effect, Effect::Stale(button));
    assert!(
        mirror
            .accessible_object(button)
            .unwrap()
            .obsolete(option_flags::OBSOLETE_PARENT)
    );
    // and attributes-changed carries no value at all
    let attributes = armed::event_bytes(&EventTest::accessible_object(
        "/boton",
        "Object",
        "AttributesChanged",
        "",
    ));
    assert_eq!(apply(&mut mirror, &attributes), Effect::Stale(button));
}

#[test]
fn children_changed_updates_count_and_marks_indices() {
    let mut mirror = mirror_loaded(false);
    let window_frame = id(&mirror, "/marco");
    let button = id(&mirror, "/boton");
    let change_event = |detail, item_index, path_child| {
        armed::event_bytes(
            &EventTest::accessible_object("/marco", "Object", "ChildrenChanged", detail)
                .with(item_index, ValueEvent::Reference(BUS, path_child)),
        )
    };
    let count = |mirror: &Mirror| {
        mirror
            .accessible_object(window_frame)
            .unwrap()
            .amount_children
    };
    // A child that the cache already had only gets its index.
    let effect = apply(&mut mirror, &change_event("add", 2, "/nuevo"));
    assert_eq!(effect, Effect::Updated(window_frame));
    let view = mirror.accessible_object(window_frame).unwrap();
    assert_eq!(view.amount_children, Some(3));
    assert!(view.obsolete(option_flags::OBSOLETE_CHILDREN));
    // the one that was there before is not counted again
    let effect = apply(&mut mirror, &change_event("add", 1, "/boton"));
    assert_eq!(effect, Effect::Updated(window_frame));
    assert_eq!(count(&mirror), Some(3));
    assert_eq!(
        mirror.accessible_object(button).unwrap().index_in_parent,
        Some(1)
    );
    // when removed, the known child leaves the mirror and subtracts
    apply(&mut mirror, &change_event("remove", 1, "/boton"));
    assert_eq!(count(&mirror), Some(2));
    assert!(mirror.accessible_object(button).is_none());
    // nobody knows whether a child that the mirror never saw was counted
    apply(&mut mirror, &change_event("remove", 0, "/noexiste"));
    assert_eq!(count(&mirror), None);
}

// An odd detail leaves the list and its order stale, and does not touch the count.
#[test]
fn an_unknown_change_of_children_keeps_the_count() {
    let mut mirror = mirror_loaded(false);
    let (window_frame, button) = (id(&mirror, "/marco"), id(&mirror, "/boton"));
    let count = |mirror: &Mirror| {
        let view = mirror.accessible_object(window_frame).unwrap();
        (
            view.amount_children,
            view.obsolete(option_flags::OBSOLETE_CHILDREN),
        )
    };
    assert_eq!(count(&mirror), (Some(2), false));
    mirror.edit(BUS, "/boton").unwrap().item_index(1);
    let index = |mirror: &Mirror| {
        let known = mirror.accessible_object(button).unwrap().index_in_parent;
        (known, mirror.plan_query(BUS, "/boton", false).item_index)
    };
    assert_eq!(index(&mirror), (Some(1), false));
    let rare = armed::event_bytes(
        &EventTest::accessible_object("/marco", "Object", "ChildrenChanged", "otra-cosa")
            .with(0, ValueEvent::Integer(0)),
    );
    assert_eq!(apply(&mut mirror, &rare), Effect::Stale(window_frame));
    assert_eq!(count(&mirror), (Some(2), true));
    assert!(index(&mirror).1, "the order of before is still trusted");
}

#[test]
fn unknown_object_and_application_events_add_no_data() {
    let mut mirror = mirror_loaded(false);
    assert_eq!(
        apply(&mut mirror, &event_state("/noexiste", "focused", true)),
        Effect::ObjectUnknown
    );
    let unrelated = armed::event_bytes(&EventTest {
        bus: ":1.77",
        ..EventTest::accessible_object("/boton", "Object", "StateChanged", "focused")
    });
    assert_eq!(apply(&mut mirror, &unrelated), Effect::ApplicationUnknown);
    let insertion = armed::event_bytes(&EventTest::accessible_object(
        "/boton",
        "Object",
        "TextChanged",
        "insert",
    ));
    assert_eq!(apply(&mut mirror, &insertion), Effect::Ignored);
    assert_eq!(mirror.objects(), 3);
}

#[test]
fn removing_application_releases_its_identifiers() {
    let mut mirror = mirror_loaded(false);
    let button = id(&mirror, "/boton");
    assert!(mirror.remove_application(BUS));
    assert!(mirror.accessible_object(button).is_none());
    assert_eq!(mirror.objects(), 0);
    assert!(!mirror.remove_application(BUS));
    // on return, the objects receive new identifiers: the old one does not come back
    let mut turnaround = mirror_loaded(false);
    let new_item = id(&turnaround, "/boton");
    assert!(turnaround.remove_application(BUS));
    turnaround.register_application(BUS).unwrap();
    let mut index_card = EntryRecord::new("/boton", ROOT);
    index_card.object_name = "otra vez";
    let correspondence = armed::items(&[index_card], false);
    let correspondence = MessageText::decode_message(&correspondence).unwrap();
    turnaround
        .load_items(BUS, ItemsCache::from_message(&correspondence).unwrap())
        .unwrap();
    assert!(turnaround.accessible_object(new_item).is_none());
    assert_ne!(id(&turnaround, "/boton"), new_item);
}

#[test]
fn identifiers_are_global_across_applications() {
    let mut mirror = Mirror::new(limits()).unwrap();
    for bus in [":1.5", ":1.6"] {
        mirror.register_application(bus).unwrap();
        let mut index_card = EntryRecord::new("/mismo", ROOT);
        index_card.bus = bus;
        index_card.bus_parent = bus;
        index_card.object_name = bus;
        let correspondence = armed::items(&[index_card], false);
        let correspondence = MessageText::decode_message(&correspondence).unwrap();
        mirror
            .load_items(bus, ItemsCache::from_message(&correspondence).unwrap())
            .unwrap();
    }
    let a = mirror.id_of(":1.5", "/mismo").unwrap();
    let b = mirror.id_of(":1.6", "/mismo").unwrap();
    assert_ne!(a, b);
    assert_eq!(
        mirror.accessible_object(a).unwrap().object_name,
        Some(":1.5")
    );
    assert_eq!(
        mirror.accessible_object(b).unwrap().object_name,
        Some(":1.6")
    );
    assert_eq!(mirror.reference(b), Some((":1.6", "/mismo")));
    assert_ne!(mirror.application_of(a), mirror.application_of(b));
}

#[test]
fn objects_managing_descendants_are_not_queried() {
    let mut mirror = Mirror::new(limits()).unwrap();
    mirror.register_application(BUS).unwrap();
    let mut table = EntryRecord::new("/tabla", ROOT);
    table.states = [1 << 31, 0];
    table.children = 100_000;
    let normal = EntryRecord::new("/normal", ROOT);
    let correspondence = armed::items(&[table, normal], false);
    let correspondence = MessageText::decode_message(&correspondence).unwrap();
    mirror
        .load_items(BUS, ItemsCache::from_message(&correspondence).unwrap())
        .unwrap();
    assert!(!mirror.can_query_children(id(&mirror, "/tabla")));
    assert!(mirror.can_query_children(id(&mirror, "/normal")));
}

#[test]
fn limit_evicts_least_used_entry_and_keeps_rest_consistent() {
    let mut mirror = Mirror::new(LimitsMirror {
        applications: 1,
        objects_per_application: 16,
        bytes_arena: 4096,
    })
    .unwrap();
    let application_layer = mirror.register_application(BUS).unwrap();
    let routes: Vec<String> = (0..200).map(|n| format!("/o{n}")).collect();
    for path in &routes {
        let mut index_card = EntryRecord::new(path, ROOT);
        index_card.object_name = "nombre";
        let correspondence = armed::items(&[index_card], false);
        let correspondence = MessageText::decode_message(&correspondence).unwrap();
        mirror
            .load_items(BUS, ItemsCache::from_message(&correspondence).unwrap())
            .unwrap();
        // the last thing looked at is not expelled
        let id_path = mirror.id_of(BUS, path).unwrap();
        assert!(mirror.accessible_object(id_path).is_some());
    }
    let usage = mirror.usage(application_layer).unwrap();
    assert!(usage.objects <= 16 && usage.evictions > 100);
    assert!(mirror.objects() <= 16);
    // what follows in the path index is the same as in the global index and in the table
    let living = routes
        .iter()
        .filter_map(|path| mirror.id_of(BUS, path))
        .count();
    let indicator = usize::from(mirror.id_of(BUS, ROOT).is_some());
    assert_eq!(living + indicator, usage.objects);
    assert_eq!(mirror.objects(), usage.objects);
}

#[test]
fn rejects_invalid_limits() {
    for limits in [
        LimitsMirror {
            applications: 0,
            ..limits()
        },
        LimitsMirror {
            objects_per_application: 0,
            ..limits()
        },
        LimitsMirror {
            bytes_arena: 0,
            ..limits()
        },
        LimitsMirror {
            applications: 70_000,
            ..limits()
        },
    ] {
        assert!(Mirror::new(limits).is_err());
    }
}

#[test]
fn extra_application_is_rejected_without_affecting_others() {
    let mut mirror = Mirror::new(LimitsMirror {
        applications: 2,
        ..limits()
    })
    .unwrap();
    mirror.register_application(":1.1").unwrap();
    mirror.register_application(":1.2").unwrap();
    assert!(mirror.register_application(":1.3").is_err());
    assert!(mirror.remove_application(":1.1"));
    let third_item = mirror.register_application(":1.3").unwrap();
    assert_eq!(mirror.application_layer(":1.3"), Some(third_item));
}
