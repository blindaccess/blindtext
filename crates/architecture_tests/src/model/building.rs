//! building of fake graphs, one crate or one arrow at a time, for the tests.

use super::{GraphCrates, TypeDependency};

impl GraphCrates {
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
}
