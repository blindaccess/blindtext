//! traversal of an application's live tree with `GetChildren` (f04.027).
//!
//! unlike the mirror, which is built with `Cache.GetItems` and events, this asks the application
//! node by node: role, name, states, declared child count and the actual list of children. it
//! serves as evidence to compare the tree the toolkit exposes with the one the mirror keeps (f06).
//! in idea it is equivalent to orca's `dump-tree.py`; nothing was copied from orca.
//!
//! the core ([`traverse`]) is portable and knows nothing of d-bus: it receives a function that
//! reads a node. the Linux part ([`read_node`]) builds that read with a batch of two batches per
//! node when appropriate and respects the application's health (`health.rs`): an omitted application
//! is not traversed, and one that does not answer cuts the traversal and is marked.
//!
//! everything is bounded: depth, number of nodes and total time. a tree with cycles or with
//! repeated children is not traversed twice.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use accessible_mirror::PlanQuery;
use domain::{State, StateSet};

/// an accessible object: bus name and path.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReferenceLive {
    pub bus: String,
    pub path: String,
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
    /// The children were asked and they did not come.
    pub children_failed: bool,
}

impl TokenLive {
    // Unknown or invalid states leave the children unasked, so a node that may have some is not
    // whole. Virtual containers are left out on purpose.
    fn has_unread_children(&self) -> bool {
        let unasked = self.states.is_none_or(|states| {
            states.includes(State::Invalid) && !states.includes(State::ManagesDescendants)
        });
        self.children_failed
            || unasked && self.children.is_none() && self.children_declared != Some(0)
    }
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
    /// Some children did not come, so what is below them is unknown.
    Incomplete,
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
            Self::Incomplete => "incompleto",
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
    /// children of another application, which has a tree of its own.
    pub external: usize,
    /// nodes whose children did not come or could not be asked.
    pub unread: usize,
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
            external: 0,
            unread: 0,
            end_point,
        }
    }

    // The same traversal with why it ended.
    fn ending(mut self, end_point: EndTraversal) -> Self {
        self.end_point = end_point;
        self
    }

    // Why a traversal without anything else to read ended.
    const fn end_of_all(&self) -> EndTraversal {
        if self.pruned > 0 {
            EndTraversal::Depth
        } else if self.unread > 0 {
            EndTraversal::Incomplete
        } else {
            EndTraversal::CompleteItem
        }
    }
}

/// pushes the children that are new, in reverse so that siblings are read in their order. one that is
/// repeated keeps its first place. returns how many were not new.
fn push_children(
    children: Vec<ReferenceLive>,
    tier: usize,
    pending_items: &mut Vec<(ReferenceLive, usize)>,
    mut fresh: impl FnMut(&ReferenceLive) -> bool,
) -> usize {
    let total = children.len();
    let children = children.into_iter().filter(|child| fresh(child));
    let children: Vec<_> = children.map(|child| (child, tier)).collect();
    let repeated = total - children.len();
    pending_items.extend(children.into_iter().rev());
    repeated
}

/// traverses the tree from `root` depth-first, reading each node with `read_from`.
pub fn traverse(
    root: ReferenceLive,
    limits: LimitsTraversal,
    mut read_from: impl FnMut(&ReferenceLive) -> Reading,
) -> Traversal {
    let startup_state = Instant::now();
    let is_over = || startup_state.elapsed() >= limits.timeout_total;
    let mut traversal = Traversal::blank(EndTraversal::CompleteItem);
    let mut seen_items: HashSet<ReferenceLive> = HashSet::new();
    seen_items.insert(root.clone());
    let mut pending_items = vec![(root, 0_usize)];
    while let Some((reference, tier)) = pending_items.pop() {
        if traversal.nodes.len() >= limits.limit_nodes {
            return traversal.ending(EndTraversal::Cap);
        }
        if is_over() {
            return traversal.ending(EndTraversal::Time);
        }
        let Reading::EntryRecord(index_card) = read_from(&reference) else {
            // the last node only had what was left of the whole time
            return traversal.ending(if is_over() {
                EndTraversal::Time
            } else {
                EndTraversal::WithoutResponse
            });
        };
        let mut children = index_card.children.clone().unwrap_or_default();
        traversal.unread += usize::from(index_card.has_unread_children());
        let total = children.len();
        children.retain(|child| child.bus == reference.bus);
        traversal.external += total - children.len();
        traversal.nodes.push(NodeLive {
            tier,
            reference,
            index_card,
        });
        if tier >= limits.depth && !children.is_empty() {
            traversal.pruned += 1;
            continue;
        }
        let fresh = |child: &ReferenceLive| seen_items.insert(child.clone());
        traversal.reiterated_items += push_children(children, tier + 1, &mut pending_items, fresh);
    }
    let end_point = traversal.end_of_all();
    traversal.ending(end_point)
}

#[cfg(target_os = "linux")]
mod node;
#[cfg(target_os = "linux")]
pub use linux::traverse_application;
#[cfg(target_os = "linux")]
pub use node::read_node;

use crate::batch::{ModeToken, QUERIES_OF_PLAN, Query, queries_of_plan};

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
    use std::time::{Duration, Instant};

    use super::node::read_node;
    use super::{EndTraversal, LimitsTraversal, Reading, ReferenceLive, Traversal, traverse};
    use crate::batch::ModeToken;
    use crate::service::ServiceMirror;
    use accessible_mirror::PATH_ROOT;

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
            path: PATH_ROOT.to_owned(),
        };
        let mut replied = false;
        let mut closed_item = false;
        // Qt and those of unknown toolkit are not sent `GetAll` (decision 0067)
        let operation_mode = ModeToken::of_toolkit(
            service
                .label_of(bus)
                .and_then(|accessible_label| accessible_label.toolkit()),
        );
        let session = service.bus();
        let start = Instant::now();
        let traversal = traverse(root, limits, |node| {
            let left = limits.timeout_total.saturating_sub(start.elapsed());
            let timeout = timeout_node.min(left);
            if let Ok(reading) = read_node(session, node, timeout, operation_mode) {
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

    fn ref_(path: &str) -> ReferenceLive {
        ReferenceLive {
            bus: ":1.1".to_owned(),
            path: path.to_owned(),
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
            let children = mapping.get(&node.path).cloned().unwrap_or_default();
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
            .map(|n| (n.tier, n.reference.path.as_str()))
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

    // A child that comes twice is read in its first place, also when the limit leaves no room for more.
    #[test]
    fn a_repeated_child_keeps_its_first_place() {
        let tree: &[(&str, &[&str])] = &[("/root", &["/a", "/b", "/a"])];
        let whole = traverse(ref_("/root"), limits(10, 100), reader(tree));
        assert_eq!(routes(&whole), [(0, "/root"), (1, "/a"), (1, "/b")]);
        assert_eq!(whole.reiterated_items, 1);
        let cut = traverse(ref_("/root"), limits(10, 2), reader(tree));
        assert_eq!(routes(&cut), [(0, "/root"), (1, "/a")]);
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
            if node.path == "/b" {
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

    // The children that did not come may be many, and those of another application are not of this.
    #[test]
    fn missing_children_leave_the_tree_incomplete() {
        let read = |failed: bool| {
            let reader = move |node: &ReferenceLive| {
                let other = ReferenceLive {
                    bus: ":1.2".to_owned(),
                    path: "/other".to_owned(),
                };
                let is_root = node.path == "/a";
                Reading::EntryRecord(TokenLive {
                    children: is_root.then(|| vec![ref_("/b"), other]),
                    children_declared: (!is_root).then_some(0),
                    children_failed: failed && !is_root,
                    ..TokenLive::default()
                })
            };
            traverse(ref_("/a"), limits(10, 100), reader)
        };
        let whole = read(false);
        assert_eq!(routes(&whole), [(0, "/a"), (1, "/b")]);
        assert_eq!(
            (whole.external, whole.end_point),
            (1, EndTraversal::CompleteItem)
        );
        assert_eq!(read(true).end_point, EndTraversal::Incomplete);
    }

    // GetState was refused: what hangs from the node was never asked.
    #[test]
    fn unknown_states_with_possible_children_leave_the_tree_incomplete() {
        for (declared, end_point, unread) in [
            (Some(2), EndTraversal::Incomplete, 1),
            (None, EndTraversal::Incomplete, 1),
            (Some(0), EndTraversal::CompleteItem, 0),
        ] {
            let r = traverse(ref_("/a"), limits(10, 100), |_| {
                Reading::EntryRecord(TokenLive {
                    children_declared: declared,
                    with_error: true,
                    ..TokenLive::default()
                })
            });
            assert_eq!((r.end_point, r.unread), (end_point, unread), "{declared:?}");
        }
    }

    // The time of the last node ends with the one of the whole tree.
    #[test]
    fn a_slow_last_node_ends_by_time() {
        let short = LimitsTraversal {
            timeout_total: Duration::from_millis(20),
            ..limits(10, 100)
        };
        let r = traverse(ref_("/a"), short, |_| {
            std::thread::sleep(Duration::from_millis(30));
            Reading::WithoutResponse
        });
        assert_eq!(r.end_point, EndTraversal::Time);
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
            let quantity = queries_of_node(ModeToken::of_toolkit(toolkit), &mut destination);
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
        let quantity = queries_of_node(ModeToken::of_toolkit(Some("gtk")), &mut destination);
        assert_eq!(quantity, 3);
        assert_eq!(
            destination[..3],
            [Query::EntryRecord, Query::Role, Query::States]
        );
    }
}
