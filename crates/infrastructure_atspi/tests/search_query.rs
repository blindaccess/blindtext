//! stores what a loose query or a batch returns, and decides what remains to be queried.

#![allow(clippy::unwrap_used)]

use domain::{Role, State, StateSet};
use infrastructure_atspi::mirror::attributes::{
    Attributes, Relation, Relations, add_attribute, add_relation,
};
use infrastructure_atspi::mirror::interfaces::Interfaces;
use infrastructure_atspi::mirror::table::option_flags;
use infrastructure_atspi::mirror::{LimitsMirror, Mirror};

const BUS: &str = ":1.9";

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

fn finish_work(mirror: &mut Mirror, file_path: &str, parent_node: Option<(&str, &str)>) {
    let mut editor = mirror.edit(BUS, file_path).unwrap();
    editor.index_card("nombre", "descripcion", 3, parent_node);
    editor.role(43);
    editor.states(StateSet::desde_bits(1 << 12));
    let mut interfaces = Interfaces::default();
    interfaces.add_to_end("org.a11y.atspi.Text");
    editor.interfaces(interfaces);
}

#[test]
fn new_object_requires_all_fields_but_complete_object_only_needs_attributes_and_relations() {
    let mut mirror = mirror();
    let plan = mirror.plan_query(BUS, "/o", true);
    assert_eq!(
        plan.requests(),
        7,
        "ficha, índice, rol, estados, interfaces, atributos y relaciones"
    );
    // un ancestro no necesita atributos ni relaciones
    assert_eq!(mirror.plan_query(BUS, "/o", false).requests(), 5);
    finish_work(&mut mirror, "/o", Some((BUS, "/padre")));
    let plan = mirror.plan_query(BUS, "/o", true);
    assert!(plan.attributes && plan.relations);
    assert!(!plan.index_card && !plan.role && !plan.states && !plan.interfaces);
    assert!(plan.item_index, "el índice no vino en ninguna respuesta");
    mirror.edit(BUS, "/o").unwrap().item_index(2);
    let mut editor = mirror.edit(BUS, "/o").unwrap();
    editor.attributes(b"");
    editor.relations(b"");
    assert!(mirror.plan_query(BUS, "/o", true).blank());
    // an application that did not register also needs everything
    assert_eq!(mirror.plan_query(":1.77", "/o", true).requests(), 7);
}

#[test]
fn queried_item_enters_mirror_and_no_longer_counts_as_marker() {
    let mut mirror = mirror();
    let id = mirror.edit(BUS, "/o").unwrap().id().unwrap();
    assert!(mirror.accessible_object(id).is_none(), "marcador");
    finish_work(&mut mirror, "/o", Some((BUS, "/padre")));
    let view = mirror.accessible_object(id).unwrap();
    assert_eq!(view.object_name, Some("nombre"));
    assert_eq!(view.role, Role::from_value(43));
    assert!(view.states.includes(State::Focused));
    assert!(view.interfaces.has("org.a11y.atspi.Text"));
    assert_eq!(view.amount_children, Some(3));
    assert_eq!(mirror.parent_of(BUS, "/o"), Some((BUS, "/padre")));
    let parent_node = mirror.id_de(BUS, "/padre").unwrap();
    assert!(
        mirror.accessible_object(parent_node).is_none(),
        "el padre sigue siendo marcador"
    );
    assert_eq!(view.parent_node, mirror.id_de(BUS, "/padre"));
}

#[test]
fn attributes_and_relations_round_trip_in_order() {
    let mut mirror = mirror();
    finish_work(&mut mirror, "/o", Some((BUS, "/org/a11y/atspi/null")));
    let mut bundle = Vec::new();
    add_attribute(&mut bundle, "class", "GtkButton");
    add_attribute(&mut bundle, "id", "ok");
    let mut relations = Vec::new();
    add_relation(&mut relations, 2, BUS, "/etiqueta");
    {
        let mut editor = mirror.edit(BUS, "/o").unwrap();
        editor.attributes(&bundle);
        editor.relations(&relations);
    }
    let id = mirror.id_de(BUS, "/o").unwrap();
    let pairs: Vec<_> = mirror.attributes(id).unwrap().collect();
    assert_eq!(pairs, [("class", "GtkButton"), ("id", "ok")]);
    assert_eq!(
        mirror.relations(id).unwrap().collect::<Vec<_>>(),
        [Relation {
            value_type: 2,
            bus: BUS,
            file_path: "/etiqueta"
        }]
    );
    assert!(
        !mirror
            .accessible_object(id)
            .unwrap()
            .obsolete(option_flags::OBSOLETE_ATTRIBUTES)
    );
    assert_eq!(
        Attributes::new_entries(&bundle).retrieve_value("id"),
        Some("ok")
    );
    assert_eq!(Relations::new_items(&[]).count(), 0);
}

#[test]
fn parent_from_another_bus_is_external_and_has_no_identifier() {
    let mut mirror = mirror();
    finish_work(
        &mut mirror,
        "/o",
        Some(("org.a11y.atspi.Registry", "/raiz")),
    );
    let id = mirror.id_de(BUS, "/o").unwrap();
    assert_eq!(mirror.accessible_object(id).unwrap().parent_node, None);
    assert_eq!(mirror.objects(), 1, "no se crea ningún marcador ajeno");
}
