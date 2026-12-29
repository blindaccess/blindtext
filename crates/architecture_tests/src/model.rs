//! crate graph model: who depends on whom and with what kind of dependency.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;

/// kind of a dependency according to cargo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TypeDependency {
    Normal,
    Development,
    Compilation,
}

impl TypeDependency {
    /// name for messages, in lowercase.
    #[must_use]
    pub fn explain(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Development => "de desarrollo",
            Self::Compilation => "de compilación",
        }
    }
}

/// an arrow of the graph: the origin crate depends on `destination`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Dependency {
    pub destination: String,
    pub value_type: TypeDependency,
}

/// a crate in the graph, own or external.
#[derive(Clone, Debug, Default)]
pub struct NodeCrate {
    pub own: bool,
    /// crate folder. Only own crates read from cargo know it.
    pub directory: Option<PathBuf>,
    /// root files of the library and binary targets.
    pub roots: Vec<PathBuf>,
    /// additional cargo targets, such as tests and build scripts.
    pub sources_additional: Vec<PathBuf>,
    pub requirements: BTreeSet<Dependency>,
}

/// a crate reachable through normal dependencies, with the path from the origin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reached {
    pub object_name: String,
    /// from the origin to `object_name`, both included.
    pub pathway: Vec<String>,
}

/// dependency graph between crates, indexed by package name.
///
/// if two versions of the same package coexist, their arrows are merged under the same name: the
/// check is conservative.
#[derive(Clone, Debug, Default)]
pub struct GraphCrates {
    nodes: BTreeMap<String, NodeCrate>,
}

impl GraphCrates {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// adds an own crate and returns the graph, to build fake graphs in tests.
    #[must_use]
    pub fn with_own(mut self, object_name: &str) -> Self {
        self.add_crate(object_name, true);
        self
    }

    /// adds an external crate and returns the graph.
    #[must_use]
    pub fn with_external(mut self, object_name: &str) -> Self {
        self.add_crate(object_name, false);
        self
    }

    /// adds an arrow and returns the graph. Creates as external the crates that are missing.
    #[must_use]
    pub fn with_dependency(
        mut self,
        origin_state: &str,
        destination: &str,
        value_type: TypeDependency,
    ) -> Self {
        self.add_dependency(origin_state, destination, value_type);
        self
    }

    /// adds a crate if it does not exist. If it already existed as external and is now own, it
    /// marks it as own.
    pub fn add_crate(&mut self, object_name: &str, own: bool) -> &mut NodeCrate {
        let node = self.nodes.entry(object_name.to_owned()).or_default();
        node.own |= own;
        node
    }

    pub fn add_dependency(
        &mut self,
        origin_state: &str,
        destination: &str,
        value_type: TypeDependency,
    ) {
        self.add_crate(destination, false);
        self.add_crate(origin_state, false)
            .requirements
            .insert(Dependency {
                destination: destination.to_owned(),
                value_type,
            });
    }

    #[must_use]
    pub fn node(&self, object_name: &str) -> Option<&NodeCrate> {
        self.nodes.get(object_name)
    }

    #[must_use]
    pub fn is_own(&self, object_name: &str) -> bool {
        self.node(object_name).is_some_and(|node| node.own)
    }

    /// names of the own crates, in alphabetical order.
    pub fn names_own(&self) -> impl Iterator<Item = &str> {
        self.nodes
            .iter()
            .filter(|(_, node)| node.own)
            .map(|(object_name, _)| object_name.as_str())
    }

    #[must_use]
    pub fn amount_own(&self) -> usize {
        self.names_own().count()
    }

    /// direct dependencies of a crate, of any kind.
    pub fn requirements(&self, origin_state: &str) -> impl Iterator<Item = &Dependency> {
        self.node(origin_state)
            .into_iter()
            .flat_map(|node| node.requirements.iter())
    }

    /// everything reachable from `origin_state` following only normal dependencies, in order of
    /// proximity. Does not include `origin_state` itself.
    #[must_use]
    pub fn reachable_normal(&self, origin_state: &str) -> Vec<Reached> {
        self.reachable(origin_state, &[TypeDependency::Normal])
    }

    /// everything reachable from `origin_state` following normal and build dependencies: what is compiled
    /// and run when building the crate. Development dependencies do not count.
    #[must_use]
    pub fn reachable_compiled(&self, origin_state: &str) -> Vec<Reached> {
        self.reachable(
            origin_state,
            &[TypeDependency::Normal, TypeDependency::Compilation],
        )
    }

    fn reachable(&self, origin_state: &str, types: &[TypeDependency]) -> Vec<Reached> {
        let mut seen_items: BTreeSet<&str> = BTreeSet::from([origin_state]);
        let mut pending_items: VecDeque<Vec<&str>> = VecDeque::from([vec![origin_state]]);
        let mut outcome = Vec::new();
        while let Some(pathway) = pending_items.pop_front() {
            let Some(&last_entry) = pathway.last() else {
                continue;
            };
            for dependency in self.requirements(last_entry) {
                if !types.contains(&dependency.value_type)
                    || !seen_items.insert(dependency.destination.as_str())
                {
                    continue;
                }
                let mut new_item = pathway.clone();
                new_item.push(dependency.destination.as_str());
                outcome.push(Reached {
                    object_name: dependency.destination.clone(),
                    pathway: new_item.iter().map(|&part| part.to_owned()).collect(),
                });
                pending_items.push_back(new_item);
            }
        }
        outcome
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn graph_of_example() -> GraphCrates {
        GraphCrates::new()
            .with_own("a")
            .with_own("b")
            .with_external("serde")
            .with_dependency("a", "b", TypeDependency::Normal)
            .with_dependency("b", "serde", TypeDependency::Normal)
            .with_dependency("a", "proptest", TypeDependency::Development)
            .with_dependency("proptest", "rand", TypeDependency::Normal)
            .with_dependency("a", "cc", TypeDependency::Compilation)
    }

    #[test]
    fn distinguishes_owned_from_external_crates() {
        let object_graph = graph_of_example();
        assert_eq!(object_graph.names_own().collect::<Vec<_>>(), ["a", "b"]);
        assert!(object_graph.is_own("a"));
        assert!(!object_graph.is_own("serde"));
        assert!(!object_graph.is_own("no_existe"));
        assert_eq!(object_graph.amount_own(), 2);
    }

    #[test]
    fn marking_seen_external_crate_as_own_updates_classification() {
        let object_graph = GraphCrates::new()
            .with_dependency("a", "b", TypeDependency::Normal)
            .with_own("b");
        assert!(object_graph.is_own("b"));
        assert!(!object_graph.is_own("a"));
    }

    #[test]
    fn direct_dependencies_preserve_their_type() {
        let object_graph = graph_of_example();
        let types: Vec<_> = object_graph
            .requirements("a")
            .map(|d| (d.destination.as_str(), d.value_type))
            .collect();
        assert_eq!(
            types,
            [
                ("b", TypeDependency::Normal),
                ("cc", TypeDependency::Compilation),
                ("proptest", TypeDependency::Development),
            ]
        );
        assert_eq!(object_graph.requirements("no_existe").count(), 0);
    }

    #[test]
    fn repeated_same_arrow_counts_once() {
        let object_graph = GraphCrates::new()
            .with_dependency("a", "b", TypeDependency::Normal)
            .with_dependency("a", "b", TypeDependency::Normal)
            .with_dependency("a", "b", TypeDependency::Development);
        assert_eq!(object_graph.requirements("a").count(), 2);
    }

    #[test]
    fn normal_reachability_includes_transitive_paths() {
        let object_graph = graph_of_example();
        let reached_items = object_graph.reachable_normal("a");
        let names: Vec<_> = reached_items
            .iter()
            .map(|x| x.object_name.as_str())
            .collect();
        assert_eq!(names, ["b", "serde"]);
        assert_eq!(reached_items[1].pathway, ["a", "b", "serde"]);
    }

    #[test]
    fn normal_dependencies_exclude_dev_and_build_dependencies() {
        let object_graph = graph_of_example();
        let names: Vec<_> = object_graph
            .reachable_normal("a")
            .into_iter()
            .map(|x| x.object_name)
            .collect();
        assert!(!names.contains(&"proptest".to_owned()));
        assert!(!names.contains(&"rand".to_owned()));
        assert!(!names.contains(&"cc".to_owned()));
    }

    #[test]
    fn compiled_reachable_dependencies_include_build_but_exclude_dev() {
        let object_graph =
            graph_of_example().with_dependency("cc", "cc_interno", TypeDependency::Normal);
        let reached_items = object_graph.reachable_compiled("a");
        let names: Vec<_> = reached_items
            .iter()
            .map(|x| x.object_name.as_str())
            .collect();
        assert_eq!(names, ["b", "cc", "serde", "cc_interno"]);
        assert_eq!(reached_items[3].pathway, ["a", "cc", "cc_interno"]);
    }

    #[test]
    fn normal_reachability_handles_cycles_and_excludes_source() {
        let object_graph = GraphCrates::new()
            .with_dependency("a", "b", TypeDependency::Normal)
            .with_dependency("b", "a", TypeDependency::Normal);
        let names: Vec<_> = object_graph
            .reachable_normal("a")
            .into_iter()
            .map(|x| x.object_name)
            .collect();
        assert_eq!(names, ["b"]);
    }
}
