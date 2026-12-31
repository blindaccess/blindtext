//! The live tree of each application, compared with the mirror.

use std::collections::HashSet;
use std::time::Duration;

use accessible_mirror::Mirror;
use domain::Role;
use infrastructure_atspi::service::ServiceMirror;
use infrastructure_atspi::traversal_live::{
    EndTraversal, LimitsTraversal, NodeLive, Traversal, traverse_application,
};
use messages::text_role;

use super::Outcome;
use super::linux::TIMEOUT_REQUEST;
use crate::diagnostics::output_result::{Output, names_of_states, number};
use crate::diagnostics::text_line::Data;
use crate::diagnostics::texts;
use crate::order::TreeOptions;

/// total time spent on an application's live tree.
const TIMEOUT_TRAVERSAL: Duration = Duration::from_secs(30);

/// Compares the live tree of each application with the mirror.
pub(super) fn dump_live(
    output_result: &mut Output<'_>,
    service: &mut ServiceMirror,
    options: &TreeOptions,
) -> Outcome {
    let buses: Vec<String> = service
        .mirror()
        .applications()
        .map(|(_, bus)| bus.to_owned())
        .collect();
    let limits = LimitsTraversal {
        depth: options.depth,
        limit_nodes: options.limit_nodes,
        timeout_total: TIMEOUT_TRAVERSAL,
    };
    for bus in buses {
        let traversal = traverse_application(service, &bus, limits, TIMEOUT_REQUEST);
        print_traversal(output_result, service, &bus, &traversal)?;
    }
    Ok(())
}

/// first the summary and the comparison with the mirror, then one node per line.
fn print_traversal(
    output_result: &mut Output<'_>,
    service: &ServiceMirror,
    bus: &str,
    traversal: &Traversal,
) -> Outcome {
    output_result.text_line(
        texts::TYPE_TRAVERSAL,
        &[
            ("bus", bus.into()),
            ("fin", traversal.end_point.lexical_item().into()),
            ("nodos", number(traversal.nodes.len())),
            ("podados", number(traversal.pruned)),
            ("repetidos", number(traversal.reiterated_items)),
            ("externos", number(traversal.external)),
            ("sin_leer", number(traversal.unread)),
        ],
    )?;
    if traversal.end_point != EndTraversal::Omitted {
        print_comparison(output_result, service, bus, traversal)?;
    }
    for node in &traversal.nodes {
        output_result.text_line(texts::TYPE_NODE, &fields_node(node))?;
    }
    Ok(())
}

/// counts the live tree's objects against the mirror's. the difference is only valid as a test
/// if the walk was complete (`valid_state`): a truncated one always sees fewer.
fn print_comparison(
    output_result: &mut Output<'_>,
    service: &ServiceMirror,
    bus: &str,
    traversal: &Traversal,
) -> Outcome {
    let mirror = service.mirror();
    let living: HashSet<(&str, &str)> = traversal
        .nodes
        .iter()
        .map(|n| (n.reference.bus.as_str(), n.reference.file_path.as_str()))
        .collect();
    let only_live = living
        .iter()
        .filter(|(b, r)| mirror.id_of(b, r).is_none())
        .count();
    let (in_mirror, only_mirror) = count_in_mirror(mirror, bus, &living);
    let difference = i64::try_from(traversal.nodes.len()).unwrap_or(i64::MAX)
        - i64::try_from(in_mirror).unwrap_or(i64::MAX);
    output_result.text_line(
        texts::TYPE_COMPARISON,
        &[
            ("bus", bus.into()),
            ("vivos", number(traversal.nodes.len())),
            ("espejo", number(in_mirror)),
            ("diferencia", difference.into()),
            ("solo_vivo", number(only_live)),
            ("solo_espejo", number(only_mirror)),
            (
                "valido",
                (traversal.end_point == EndTraversal::CompleteItem).into(),
            ),
        ],
    )?;
    Ok(())
}

/// how many objects the mirror has, and how many of them the live tree does not.
fn count_in_mirror(mirror: &Mirror, bus: &str, living: &HashSet<(&str, &str)>) -> (usize, usize) {
    mirror
        .application_layer(bus)
        .map_or((0, 0), |application_layer| {
            let total = mirror
                .usage(application_layer)
                .map_or(0, |usage| usage.objects);
            let only = mirror
                .objects_of(application_layer)
                .filter(|view| {
                    mirror
                        .reference(view.id)
                        .is_some_and(|reference| !living.contains(&reference))
                })
                .count();
            (total, only)
        })
}

fn fields_node(node: &NodeLive) -> Vec<(&'static str, Data)> {
    let index_card = &node.index_card;
    let role = index_card.role.map_or_else(String::new, |input_value| {
        text_role(Role::from_value(input_value)).to_owned()
    });
    let states = index_card
        .states
        .map_or_else(String::new, |e| names_of_states(e).join(","));
    vec![
        ("nivel", number(node.tier)),
        ("rol", role.into()),
        (
            "nombre",
            index_card.object_name.clone().unwrap_or_default().into(),
        ),
        (
            "hijos",
            index_card.children_declared.map_or(-1, i64::from).into(),
        ),
        (
            "listados",
            index_card
                .children
                .as_ref()
                .map_or(-1, |h| i64::try_from(h.len()).unwrap_or(i64::MAX))
                .into(),
        ),
        ("estados", states.into()),
        ("error", index_card.with_error.into()),
        (
            "objeto",
            format!("{}{}", node.reference.bus, node.reference.file_path).into(),
        ),
    ]
}
