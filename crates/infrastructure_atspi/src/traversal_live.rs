//! traversal of an application's live tree with `GetChildren` (f04.027).
//!
//! unlike the mirror, which is built with `Cache.GetItems` and events, this asks the application
//! node by node: role, name, states, declared child count and the actual list of children. it
//! serves as evidence to compare the tree the toolkit exposes with the one the mirror keeps (f06).
//! in idea it is equivalent to orca's `dump-tree.py`; nothing was copied from orca.
//!
//! the core ([`traverse`]) is portable and knows nothing of d-bus: it receives a function that
//! reads a node. the Linux part ([`read_node`]) builds that read with a batch of two batches per
//! node when appropriate and respects the application's health (`salud.rs`): an omitted application
//! is not traversed, and one that does not answer cuts the traversal and is marked.
//!
//! everything is bounded: depth, number of nodes and total time. a tree with cycles or with
//! repeated children is not traversed twice.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use domain::StateSet;

/// root path of an application.
pub const PATH_ROOT: &str = "/org/a11y/atspi/accessible/root";

/// an accessible object: bus name and path.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReferenceLive {
    pub bus: String,
    pub file_path: String,
}

/// traversal limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitsTraversal {
    /// deepest level read; the root is level 0.
    pub depth: usize,
    /// maximum number of nodes read in the application.
    pub limit_nodes: usize,
    /// total time of the application; once expired, the traversal stops with what it has.
    pub timeout_total: Duration,
}

/// what a live node reported.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TokenLive {
    pub role: Option<u32>,
    pub object_name: Option<String>,
    pub states: Option<StateSet>,
    /// `ChildCount` declared by the object; `None` if it did not state it.
    pub children_declared: Option<i32>,
    /// `GetChildren`; `None` if it failed or was skipped due to unknown states or virtual
    /// descendants.
    pub children: Option<Vec<ReferenceLive>>,
    /// some request of the node ended with a remote or unreadable error.
    pub with_error: bool,
}

/// result of reading a node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reading {
    EntryRecord(TokenLive),
    /// the application did not answer in time: the traversal is cut.
    WithoutResponse,
}

/// a node read, with its level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeLive {
    pub tier: usize,
    pub reference: ReferenceLive,
    pub index_card: TokenLive,
}

/// why the traversal ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndTraversal {
    /// the whole reachable tree was read.
    CompleteItem,
    /// children were left unread due to the depth limit.
    Depth,
    /// the node cap was reached.
    Cap,
    /// the total time ran out.
    Time,
    /// a request expired: the application does not answer.
    WithoutResponse,
    /// the application was omitted by health and was not asked anything.
    Omitted,
}

impl EndTraversal {
    /// short word for the output.
    #[must_use]
    pub const fn lexical_item(self) -> &'static str {
        match self {
            Self::CompleteItem => "completo",
            Self::Depth => "profundidad",
            Self::Cap => "tope",
            Self::Time => "tiempo",
            Self::WithoutResponse => "sin_respuesta",
            Self::Omitted => "omitida",
        }
    }
}

/// the tree read, in reading order (parent before children, siblings in their order).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Traversal {
    pub nodes: Vec<NodeLive>,
    /// children that were not read because they had already been seen (cycles or repeats).
    pub reiterated_items: usize,
    /// nodes with children that were not descended into because of the depth limit.
    pub pruned: usize,
    pub end_point: EndTraversal,
}

impl Traversal {
    /// empty traversal with its reason.
    #[must_use]
    pub const fn blank(end_point: EndTraversal) -> Self {
        Self {
            nodes: Vec::new(),
            reiterated_items: 0,
            pruned: 0,
            end_point,
        }
    }
}

/// traverses the tree from `raiz` depth-first, reading each node with `leer`.
pub fn traverse(
    root: ReferenceLive,
    limits: LimitsTraversal,
    mut read_from: impl FnMut(&ReferenceLive) -> Reading,
) -> Traversal {
    let startup_state = Instant::now();
    let mut traversal = Traversal::blank(EndTraversal::CompleteItem);
    let mut seen_items: HashSet<ReferenceLive> = HashSet::new();
    seen_items.insert(root.clone());
    let mut pending_items = vec![(root, 0_usize)];
    while let Some((reference, tier)) = pending_items.pop() {
        if traversal.nodes.len() >= limits.limit_nodes {
            traversal.end_point = EndTraversal::Cap;
            return traversal;
        }
        if startup_state.elapsed() >= limits.timeout_total {
            traversal.end_point = EndTraversal::Time;
            return traversal;
        }
        let index_card = match read_from(&reference) {
            Reading::EntryRecord(index_card) => index_card,
            Reading::WithoutResponse => {
                traversal.end_point = EndTraversal::WithoutResponse;
                return traversal;
            }
        };
        let children = index_card.children.clone().unwrap_or_default();
        traversal.nodes.push(NodeLive {
            tier,
            reference,
            index_card,
        });
        if children.is_empty() {
            continue;
        }
        if tier >= limits.depth {
            traversal.pruned += 1;
            continue;
        }
        // they are pushed in reverse so that siblings are read in their order
        for child in children.into_iter().rev() {
            if seen_items.insert(child.clone()) {
                pending_items.push((child, tier + 1));
            } else {
                traversal.reiterated_items += 1;
            }
        }
    }
    if traversal.pruned > 0 {
        traversal.end_point = EndTraversal::Depth;
    }
    traversal
}

#[cfg(target_os = "linux")]
mod node;
#[cfg(target_os = "linux")]
pub use linux::traverse_application;
#[cfg(target_os = "linux")]
pub use node::read_node;

use crate::batch::{ModeToken, QUERIES_OF_PLAN, Query, queries_of_plan};
use crate::mirror::PlanQuery;

/// requests of a live node, without counting the children: the card —which with `Properties.Get` is
/// four— the role and the states. the choice of the card's mode follows decision 0067 and comes
/// from the application's toolkit, as in the focus batch.
// outside Linux only the tests use it: the live traversal is Linux-only
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn queries_of_node(
    operation_mode: ModeToken,
    destination: &mut [Query; QUERIES_OF_PLAN],
) -> usize {
    let only_token = PlanQuery {
        index_card: true,
        ..PlanQuery::default()
    };
    let mut quantity = queries_of_plan(only_token, operation_mode, destination);
    for search_query in [Query::Role, Query::States] {
        if let Some(gap) = destination.get_mut(quantity) {
            *gap = search_query;
            quantity += 1;
        }
    }
    quantity
}

#[cfg(target_os = "linux")]
mod linux {
    use std::time::Duration;

    use super::node::read_node;
    use super::{
        EndTraversal, LimitsTraversal, PATH_ROOT, Reading, ReferenceLive, Traversal, traverse,
    };
    use crate::batch::ModeToken;
    use crate::service::ServiceMirror;

    /// traverses the live tree of the application `bus` over the accessibility bus. an application
    /// omitted by health is not touched; one that does not answer is marked, and one that answers
    /// is cleared from the mark.
    pub fn traverse_application(
        service: &mut ServiceMirror,
        bus: &str,
        limits: LimitsTraversal,
        timeout_node: Duration,
    ) -> Traversal {
        if service.omitted_item(bus) {
            return Traversal::blank(EndTraversal::Omitted);
        }
        let root = ReferenceLive {
            bus: bus.to_owned(),
            file_path: PATH_ROOT.to_owned(),
        };
        let mut replied = false;
        let mut closed_item = false;
        // Qt and those of unknown toolkit are not sent `GetAll` (decision 0067)
        let operation_mode = ModeToken::de_toolkit(
            service
                .label_of(bus)
                .and_then(|accessible_label| accessible_label.toolkit()),
        );
        let session = service.bus();
        let traversal = traverse(root, limits, |node| {
            if let Ok(reading) = read_node(session, node, timeout_node, operation_mode) {
                replied |= matches!(reading, Reading::EntryRecord(_));
                reading
            } else {
                // the loop closed: nothing more to ask
                closed_item = true;
                Reading::WithoutResponse
            }
        });
        if traversal.end_point == EndTraversal::WithoutResponse {
            // if the loop closed, it is not the application's fault: it is not marked
            if !closed_item {
                service.mark_without_response(bus);
            }
        } else if replied {
            service.give_life(bus);
        }
        traversal
    }
}

#[cfg(test)]
mod test_suite {
    use std::collections::HashMap;

    use super::*;

    fn ref_(file_path: &str) -> ReferenceLive {
        ReferenceLive {
            bus: ":1.1".to_owned(),
            file_path: file_path.to_owned(),
        }
    }

    fn limits(depth: usize, limit_nodes: usize) -> LimitsTraversal {
        LimitsTraversal {
            depth,
            limit_nodes,
            timeout_total: Duration::from_secs(10),
        }
    }

    /// test tree: path -> children.
    fn reader(tree: &[(&str, &[&str])]) -> impl FnMut(&ReferenceLive) -> Reading {
        let mapping: HashMap<String, Vec<String>> = tree
            .iter()
            .map(|(parent_node, children)| {
                (
                    (*parent_node).to_owned(),
                    children.iter().map(|h| (*h).to_owned()).collect(),
                )
            })
            .collect();
        move |node| {
            let children = mapping.get(&node.file_path).cloned().unwrap_or_default();
            Reading::EntryRecord(TokenLive {
                children_declared: i32::try_from(children.len()).ok(),
                children: Some(children.iter().map(|h| ref_(h)).collect()),
                ..TokenLive::default()
            })
        }
    }

    fn routes(traversal: &Traversal) -> Vec<(usize, &str)> {
        traversal
            .nodes
            .iter()
            .map(|n| (n.tier, n.reference.file_path.as_str()))
            .collect()
    }

    const TREE: &[(&str, &[&str])] = &[
        ("/a", &["/b", "/c"]),
        ("/b", &["/d"]),
        ("/c", &[]),
        ("/d", &["/e"]),
    ];

    #[test]
    fn depth_first_traversal_tracks_each_node_level() {
        let r = traverse(ref_("/a"), limits(10, 100), reader(TREE));
        assert_eq!(
            routes(&r),
            [(0, "/a"), (1, "/b"), (2, "/d"), (3, "/e"), (1, "/c")]
        );
        assert_eq!(r.end_point, EndTraversal::CompleteItem);
    }

    #[test]
    fn depth_limit_prunes_and_reports_it() {
        let r = traverse(ref_("/a"), limits(1, 100), reader(TREE));
        assert_eq!(routes(&r), [(0, "/a"), (1, "/b"), (1, "/c")]);
        assert_eq!((r.end_point, r.pruned), (EndTraversal::Depth, 1));
    }

    #[test]
    fn node_limit_stops_traversal() {
        let r = traverse(ref_("/a"), limits(10, 2), reader(TREE));
        assert_eq!(r.nodes.len(), 2);
        assert_eq!(r.end_point, EndTraversal::Cap);
    }

    #[test]
    fn cycle_is_not_traversed_twice() {
        let cycle: &[(&str, &[&str])] = &[("/a", &["/b"]), ("/b", &["/a", "/b"])];
        let r = traverse(ref_("/a"), limits(10, 100), reader(cycle));
        assert_eq!(routes(&r), [(0, "/a"), (1, "/b")]);
        assert_eq!(
            (r.end_point, r.reiterated_items),
            (EndTraversal::CompleteItem, 2)
        );
    }

    #[test]
    fn no_reply_cuts_off_and_preserves_read_data() {
        let mut calls = 0;
        let r = traverse(ref_("/a"), limits(10, 100), |node| {
            calls += 1;
            if node.file_path == "/b" {
                return Reading::WithoutResponse;
            }
            Reading::EntryRecord(TokenLive {
                children: Some(vec![ref_("/b"), ref_("/c")]),
                ..TokenLive::default()
            })
        });
        assert_eq!(routes(&r), [(0, "/a")]);
        assert_eq!((r.end_point, calls), (EndTraversal::WithoutResponse, 2));
    }

    #[test]
    fn expired_total_deadline_triggers_cutoff() {
        let without_time = LimitsTraversal {
            timeout_total: Duration::ZERO,
            ..limits(10, 100)
        };
        let r = traverse(ref_("/a"), without_time, reader(TREE));
        assert_eq!(r.nodes.len(), 0);
        assert_eq!(r.end_point, EndTraversal::Time);
    }

    #[test]
    fn live_traversal_accessible_respects_toolkit() {
        let mut destination = [Query::TableIndex; QUERIES_OF_PLAN];
        // Qt and unlabelled: four `Properties.Get`, without `GetAll` (decision 0067)
        for toolkit in [Some("Qt6"), Some("qt"), None] {
            let quantity = queries_of_node(ModeToken::de_toolkit(toolkit), &mut destination);
            assert_eq!(quantity, 6, "{toolkit:?}");
            assert_eq!(
                destination[..4],
                [
                    Query::TokenName,
                    Query::TokenDescription,
                    Query::TokenParent,
                    Query::TokenChildren
                ],
                "{toolkit:?}"
            );
            assert_eq!(destination[4], Query::Role);
            assert_eq!(destination[5], Query::States);
        }
        // the rest continues with a single `GetAll`
        let quantity = queries_of_node(ModeToken::de_toolkit(Some("gtk")), &mut destination);
        assert_eq!(quantity, 3);
        assert_eq!(
            destination[..3],
            [Query::EntryRecord, Query::Role, Query::States]
        );
    }
}
