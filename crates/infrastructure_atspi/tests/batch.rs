//! each reply of the focus batch is stored in the mirror, and a malformed one does not break it.

#![allow(clippy::unwrap_used)]

use domain::{Role, State};
use infrastructure_atspi::batch::{ErrorBatch, Query, apply_response};
use infrastructure_atspi::mirror::table::option_flags;
use infrastructure_atspi::mirror::{LimitsMirror, Mirror};
use infrastructure_dbus::{
    DataFields, DirectoryPath, Flags, MessageText, MethodSignature, OrderBytes, TypeMessage,
    TypeUnique, Writer, WriterMessage,
};

const BUS: &str = ":1.3";

fn value_type(spoken_text: &str) -> TypeUnique<'_> {
    TypeUnique::new_item(spoken_text.as_bytes()).unwrap()
}

/// method return with the body that `escribir` writes.
fn return_code(signature: &str, author: impl FnOnce(&mut Writer<'_>)) -> Vec<u8> {
    let mut buffer_data = vec![0_u8; 4096];
    let data_fields = DataFields {
        serial_response: Some(3),
        signature: Some(MethodSignature::new_instance(signature.as_bytes()).unwrap()),
        ..DataFields::default()
    };
    let mut correspondence = WriterMessage::new_item(
        &mut buffer_data,
        OrderBytes::Small,
        TypeMessage::ReturnMethod,
        Flags::default(),
        5,
        &data_fields,
    )
    .unwrap();
    author(correspondence.message_body());
    correspondence.complete().unwrap().to_vec()
}

fn reference(e: &mut Writer<'_>, bus: &str, file_path: &str) {
    e.open_structure().unwrap();
    e.write_string(bus).unwrap();
    e.write_path(DirectoryPath::new_instance(file_path.as_bytes()).unwrap())
        .unwrap();
    e.close_structure();
}

fn mirror() -> Mirror {
    let mut mirror = Mirror::new_item(LimitsMirror {
        applications: 2,
        objects_per_application: 32,
        bytes_arena: 32 * 1024,
    })
    .unwrap();
    mirror.register_application(BUS).unwrap();
    mirror
}

fn apply(mirror: &mut Mirror, search_query: Query, bytes: &[u8]) -> Result<(), ErrorBatch> {
    let correspondence = MessageText::decode_message(bytes).unwrap();
    let mut draft = Vec::new();
    let mut editor = mirror.edit(BUS, "/o").unwrap();
    apply_response(search_query, &correspondence, &mut editor, &mut draft)
}

// A whole card of a button, with a parent or without it.
fn card(parent: Option<&str>) -> Vec<u8> {
    return_code("a{sv}", |e| {
        let listing = e.open_list(value_type("(sv)")).unwrap();
        for (keycode, input_value) in [("Name", "Aceptar"), ("Description", "acepta")] {
            e.open_structure().unwrap();
            e.write_string(keycode).unwrap();
            e.open_variant(value_type("s")).unwrap();
            e.write_string(input_value).unwrap();
            e.close_variant();
            e.close_structure();
        }
        if let Some(parent) = parent {
            e.open_structure().unwrap();
            e.write_string("Parent").unwrap();
            e.open_variant(value_type("(so)")).unwrap();
            reference(e, BUS, parent);
            e.close_variant();
            e.close_structure();
        }
        e.open_structure().unwrap();
        e.write_string("ChildCount").unwrap();
        e.open_variant(value_type("i")).unwrap();
        e.write_i32(4).unwrap();
        e.close_variant();
        e.close_structure();
        e.close_list(listing).unwrap();
    })
}

// A card where a property that has to be a text is a number.
fn number_as(property: &str) -> Vec<u8> {
    return_code("a{sv}", |e| {
        let listing = e.open_list(value_type("(sv)")).unwrap();
        e.open_structure().unwrap();
        e.write_string(property).unwrap();
        e.open_variant(value_type("i")).unwrap();
        e.write_i32(4).unwrap();
        e.close_variant();
        e.close_structure();
        e.close_list(listing).unwrap();
    })
}

// Answer the role, the states and the interfaces of a focused button.
fn say_what_it_is(mirror: &mut Mirror) {
    let role = return_code("u", |e| e.write_u32(43).unwrap());
    apply(mirror, Query::Role, &role).unwrap();
    let states = return_code("au", |e| {
        let listing = e.open_list(value_type("u")).unwrap();
        e.write_u32(1 << 12).unwrap();
        e.write_u32(0).unwrap();
        e.close_list(listing).unwrap();
    });
    apply(mirror, Query::States, &states).unwrap();
    let interfaces = return_code("as", |e| {
        let listing = e.open_list(value_type("s")).unwrap();
        e.write_string("org.a11y.atspi.Accessible").unwrap();
        e.write_string("org.a11y.atspi.Action").unwrap();
        e.write_string("org.gtk.Desconocida").unwrap();
        e.close_list(listing).unwrap();
    });
    apply(mirror, Query::Interfaces, &interfaces).unwrap();
}

#[test]
fn seven_queries_complete_unknown_object() {
    let mut mirror = mirror();
    apply(&mut mirror, Query::EntryRecord, &card(Some("/padre"))).unwrap();
    let item_index = return_code("i", |e| e.write_i32(2).unwrap());
    apply(&mut mirror, Query::TableIndex, &item_index).unwrap();
    say_what_it_is(&mut mirror);
    let attributes = return_code("a{ss}", |e| {
        let listing = e.open_list(value_type("(ss)")).unwrap();
        e.open_structure().unwrap();
        e.write_string("class").unwrap();
        e.write_string("GtkButton").unwrap();
        e.close_structure();
        e.close_list(listing).unwrap();
    });
    apply(&mut mirror, Query::Attributes, &attributes).unwrap();
    let relations = return_code("a(ua(so))", |e| {
        let listing = e.open_list(value_type("(ua(so))")).unwrap();
        e.open_structure().unwrap();
        e.write_u32(2).unwrap();
        let destinations = e.open_list(value_type("(so)")).unwrap();
        reference(e, BUS, "/etiqueta");
        reference(e, BUS, "/otra");
        e.close_list(destinations).unwrap();
        e.close_structure();
        e.close_list(listing).unwrap();
    });
    apply(&mut mirror, Query::Relations, &relations).unwrap();

    let id = mirror.id_de(BUS, "/o").unwrap();
    let view = mirror.accessible_object(id).unwrap();
    assert_eq!(view.object_name, Some("Aceptar"));
    assert_eq!(view.details, Some("acepta"));
    assert_eq!(view.role, Role::from_value(43));
    assert_eq!(view.amount_children, Some(4));
    assert_eq!(view.index_in_parent, Some(2));
    assert!(view.states.includes(State::Focused));
    assert!(view.interfaces.has("org.a11y.atspi.Action"));
    assert!(!view.with_data_obsolete());
    assert_eq!(view.parent_node, mirror.id_de(BUS, "/padre"));
    assert_eq!(
        mirror.attributes(id).unwrap().retrieve_value("class"),
        Some("GtkButton")
    );
    let destinations: Vec<_> = mirror.relations(id).unwrap().map(|r| r.file_path).collect();
    assert_eq!(destinations, ["/etiqueta", "/otra"]);
    assert!(mirror.plan_query(BUS, "/o", true).blank());
}

#[test]
fn wrong_reply_type_errors_and_leaves_data_stale() {
    let mut mirror = mirror();
    let spoken_text = return_code("s", |e| e.write_string("no es un rol").unwrap());
    assert_eq!(
        apply(&mut mirror, Query::Role, &spoken_text),
        Err(ErrorBatch::TypeUnexpected)
    );
    let id = mirror.id_de(BUS, "/o").unwrap();
    assert!(
        mirror.accessible_object(id).is_none(),
        "sigue siendo marcador"
    );
    assert!(mirror.plan_query(BUS, "/o", false).role);
    // and a list of states with an element that is not an integer
    let warped = return_code("as", |e| {
        let listing = e.open_list(value_type("s")).unwrap();
        e.write_string("x").unwrap();
        e.close_list(listing).unwrap();
    });
    assert!(apply(&mut mirror, Query::States, &warped).is_err());
    assert!(mirror.plan_query(BUS, "/o", false).states);
}

#[cfg(target_os = "linux")]
#[test]
fn null_relation_destination_is_ignored_and_batch_continues() {
    let mut mirror = mirror();
    let relations = return_code("a(ua(so))", |e| {
        let listing = e.open_list(value_type("(ua(so))")).unwrap();
        for (type_relation, file_path) in [
            (0, "/marcador_nulo"),
            (2, "/destino_valido"),
            (99, "/tipo_futuro"),
        ] {
            e.open_structure().unwrap();
            e.write_u32(type_relation).unwrap();
            let destinations = e.open_list(value_type("(so)")).unwrap();
            reference(e, BUS, file_path);
            e.close_list(destinations).unwrap();
            e.close_structure();
        }
        e.close_list(listing).unwrap();
    });

    apply(&mut mirror, Query::Relations, &relations).unwrap();

    let id = mirror.id_de(BUS, "/o").unwrap();
    let relations: Vec<_> = mirror.relations(id).unwrap().collect();
    assert_eq!(relations.len(), 2);
    assert_eq!(relations[0].value_type, 2);
    assert_eq!(relations[0].file_path, "/destino_valido");
    assert_eq!(relations[1].value_type, 99);
    assert_eq!(relations[1].file_path, "/tipo_futuro");
}

#[test]
fn parentless_accessible_leaves_old_parent_stale() {
    let mut mirror = mirror();
    apply(&mut mirror, Query::EntryRecord, &card(Some("/padre"))).unwrap();
    say_what_it_is(&mut mirror);
    let id = mirror.id_de(BUS, "/o").unwrap();
    let parent = mirror.id_de(BUS, "/padre");
    assert!(parent.is_some());
    let view = mirror.accessible_object(id).unwrap();
    assert_eq!(view.parent_node, parent);
    assert!(!view.obsolete(option_flags::OBSOLETE_PARENT));

    // the same card without its parent says nothing of it, and what was known is only a memory
    apply(&mut mirror, Query::EntryRecord, &card(None)).unwrap();
    let view = mirror.accessible_object(id).unwrap();
    assert!(view.obsolete(option_flags::OBSOLETE_PARENT));
    assert!(!view.obsolete(option_flags::OBSOLETE_NAME));
    assert!(mirror.plan_query(BUS, "/o", false).index_card);
}

#[test]
fn each_query_reports_method_and_arguments() {
    assert_eq!(Query::Role.member(), "GetRole");
    assert_eq!(Query::Role.interface(), "org.a11y.atspi.Accessible");
    assert_eq!(Query::EntryRecord.member(), "GetAll");
    assert_eq!(
        Query::EntryRecord.interface(),
        "org.freedesktop.DBus.Properties"
    );
    assert_eq!(Query::EntryRecord.call_arguments().signature(), b"s");
    assert_eq!(Query::States.call_arguments().signature(), b"");
}

// An answer of another type says nothing, although it is empty and nothing in it is wrong.
#[test]
fn an_empty_answer_of_another_type_is_not_taken() {
    let mut mirror = mirror();
    apply(&mut mirror, Query::EntryRecord, &card(Some("/padre"))).unwrap();
    say_what_it_is(&mut mirror);
    let object = mirror.id_de(BUS, "/o").unwrap();
    let known = |mirror: &Mirror| {
        let view = mirror.accessible_object(object).unwrap();
        (view.states, view.object_name.map(str::to_owned))
    };
    let before = known(&mirror);
    let list = |signature: &str, element: &str| {
        return_code(signature, |e| {
            let listing = e.open_list(value_type(element)).unwrap();
            e.close_list(listing).unwrap();
        })
    };
    for (query, answer) in [
        (Query::States, list("as", "s")),
        (Query::EntryRecord, list("a{ss}", "(ss)")),
        (Query::EntryRecord, number_as("Name")),
        (Query::EntryRecord, number_as("Description")),
        (Query::Attributes, list("a{sv}", "(sv)")),
    ] {
        let taken = apply(&mut mirror, query, &answer);
        assert!(matches!(taken, Err(ErrorBatch::TypeUnexpected)));
        assert_eq!(known(&mirror), before);
    }
}
