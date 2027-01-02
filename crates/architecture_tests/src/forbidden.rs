//! forbidden list: technologies that the inner layers cannot pull in, and async runtimes (d02).

use crate::layers::{Layer, layer_of};
use crate::model::{GraphCrates, Reached};
use crate::violations::{ReasonProhibition, Violation};

/// inner layers: they cannot depend, not even transitively, on the forbidden list.
pub const LAYERS_INTERNAL: [Layer; 5] = [
    Layer::Domain,
    Layer::Mirror,
    Layer::ApplicationInstance,
    Layer::Messages,
    Layer::Concurrency,
];

/// external crates forbidden for the inner layers.
pub const TECHNOLOGIES_FORBIDDEN: [&str; 10] = [
    "tokio",
    "async-std",
    "smol",
    "async-io",
    "zbus",
    "pipewire",
    "clap",
    "reqwest",
    "axum",
    "sqlx",
];

/// furthermore, the inner layers cannot reach anything that starts that way.
pub const PREFIX_FORBIDDEN: &str = "ffi_";

/// decision d02: no async runtime in any production crate.
pub const RUNTIMES_ASYNCHRONOUS: [&str; 4] = ["tokio", "async-std", "smol", "async-io"];

/// cargo treats `-` and `_` as equal in package names.
fn normalize(object_name: &str) -> String {
    object_name.to_ascii_lowercase().replace('-', "_")
}

fn is_in(listing: &[&str], object_name: &str) -> bool {
    let sought = normalize(object_name);
    listing.iter().any(|item| normalize(item) == sought)
}

fn is_forbidden_for_layer_internal(object_name: &str) -> bool {
    is_in(&TECHNOLOGIES_FORBIDDEN, object_name)
        || normalize(object_name).starts_with(PREFIX_FORBIDDEN)
}

/// why `reached` is redundant in `origin_state`, or `None` if it is allowed.
fn explanation(
    origin_state: &str,
    reached: &Reached,
    object_graph: &GraphCrates,
) -> Option<ReasonProhibition> {
    let layer = layer_of(origin_state);
    let object_name = reached.object_name.as_str();
    if let Some(layer) = layer.filter(|layer| LAYERS_INTERNAL.contains(layer))
        && is_forbidden_for_layer_internal(object_name)
    {
        // an own `ffi_*` named directly is already reported by the layer table.
        let own_direct = reached.pathway.len() == 2 && object_graph.is_own(object_name);
        return (!own_direct).then_some(ReasonProhibition::LayerInternal(layer));
    }
    let is_of_production = !layer.is_some_and(Layer::is_of_test);
    (is_of_production && is_in(&RUNTIMES_ASYNCHRONOUS, object_name))
        .then_some(ReasonProhibition::RuntimeAsynchronous)
}

/// checks, for each own crate, everything reachable through normal and build dependencies: both go
/// into the binary or run when it is built. Development dependencies do not count.
#[must_use]
pub fn check_forbidden(object_graph: &GraphCrates) -> Vec<Violation> {
    let mut violations = Vec::new();
    for origin_state in object_graph.names_own() {
        for reached in object_graph.reachable_compiled(origin_state) {
            if let Some(explanation) = explanation(origin_state, &reached, object_graph) {
                violations.push(Violation::DependencyForbidden {
                    origin_state: origin_state.to_owned(),
                    barred: reached.object_name,
                    pathway: reached.pathway,
                    explanation,
                });
            }
        }
    }
    violations.sort();
    violations.dedup();
    violations
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::model::TypeDependency::{Compilation, Development, Normal};

    fn messages_of(object_graph: &GraphCrates) -> Vec<String> {
        check_forbidden(object_graph)
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    /// failures whose origin is `crate_source`; the others carry the same if they depend on it.
    fn messages_in(object_graph: &GraphCrates, crate_source: &str) -> Vec<String> {
        check_forbidden(object_graph)
            .iter()
            .filter(|fails| {
                matches!(fails, Violation::DependencyForbidden { origin_state, .. } if origin_state == crate_source)
            })
            .map(ToString::to_string)
            .collect()
    }

    /// valid graph: allowed externals, and tokio only where it is permitted.
    fn graph_valid() -> GraphCrates {
        GraphCrates::new()
            .with_own("domain")
            .with_own("accessible_mirror")
            .with_own("application_layer")
            .with_own("messages")
            .with_own("concurrency")
            .with_own("infrastructure_dbus")
            .with_own("startup_layer")
            .with_own("end_to_end_tests")
            .with_dependency("domain", "thiserror", Normal)
            .with_dependency("application_layer", "domain", Normal)
            .with_dependency("application_layer", "serde", Normal)
            .with_dependency("serde", "serde_core", Normal)
            .with_dependency("infrastructure_dbus", "zbus", Development)
            .with_dependency("zbus", "tokio", Normal)
            .with_dependency("startup_layer", "clap", Normal)
            .with_dependency("startup_layer", "zbus", Development)
            .with_dependency("end_to_end_tests", "tokio", Normal)
    }

    #[test]
    fn valid_case_has_no_violations() {
        assert_eq!(messages_of(&graph_valid()), Vec::<String>::new());
    }

    #[test]
    fn each_forbidden_technology_fails_in_every_internal_layer() {
        for name in [
            "domain",
            "accessible_mirror",
            "application_layer",
            "messages",
            "concurrency",
        ] {
            let layer = crate::layers::layer_of(name).expect("internal crate has a layer");
            for technology in TECHNOLOGIES_FORBIDDEN {
                let object_graph = graph_valid().with_dependency(name, technology, Normal);
                // zbus pulls in tokio in this fake graph, so there may be one more failure
                assert!(
                    messages_in(&object_graph, name).contains(&format!(
                        "sobra la dependencia {technology} en {name}: la capa {layer} no puede \
                         depender de {technology}, que está en la lista prohibida"
                    )),
                    "{name} -> {technology}"
                );
            }
        }
    }

    #[test]
    fn transitive_dependency_on_forbidden_crate_also_fails() {
        let object_graph = graph_valid().with_dependency("application_layer", "zbus", Normal);
        assert_eq!(
            messages_of(&object_graph),
            [
                "sobra la dependencia tokio en application_layer: la capa aplicacion no puede depender \
                 de tokio, que está en la lista prohibida (camino: application_layer -> zbus -> tokio)",
                "sobra la dependencia zbus en application_layer: la capa aplicacion no puede depender \
                 de zbus, que está en la lista prohibida",
            ]
        );
    }

    #[test]
    fn transitive_dependency_on_owned_crate_is_detected() {
        // domain does not have tokio, but an own crate it depends on does
        let object_graph = graph_valid()
            .with_dependency("messages", "domain", Normal)
            .with_dependency("domain", "clap", Normal);
        let messages = messages_of(&object_graph);
        assert!(messages.contains(
            &"sobra la dependencia clap en messages: la capa mensajes no puede depender de clap, \
              que está en la lista prohibida (camino: messages -> domain -> clap)"
                .to_owned()
        ));
    }

    #[test]
    fn transitive_ffi_dependency_in_internal_layer_fails_architecture_check() {
        let object_graph = graph_valid()
            .with_own("ffi_linux")
            .with_own("infrastructure_speech")
            .with_dependency("domain", "infrastructure_speech", Normal)
            .with_dependency("infrastructure_speech", "ffi_linux", Normal);
        assert!(messages_of(&object_graph).contains(
            &"sobra la dependencia ffi_linux en domain: la capa dominio no puede depender de \
              ffi_linux, que está en la lista prohibida (camino: domain -> infrastructure_speech -> ffi_linux)"
                .to_owned()
        ));
    }

    #[test]
    fn layer_table_reports_direct_owned_ffi_once() {
        let object_graph = graph_valid().with_own("ffi_linux").with_dependency(
            "application_layer",
            "ffi_linux",
            Normal,
        );
        assert_eq!(messages_of(&object_graph), Vec::<String>::new());
        // the other table is the one that tells it
        let whole = crate::report::verify_graph(&object_graph);
        let [
            Violation::LayerNoAllowed {
                origin_state,
                destination,
                provenance,
                ..
            },
        ] = whole.as_slice()
        else {
            panic!("only the layer table tells it: {whole:?}");
        };
        assert_eq!(
            (origin_state.as_str(), destination.as_str()),
            ("application_layer", "ffi_linux")
        );
        let expected = crate::violations::Provenance::Manifest(Normal);
        assert_eq!(*provenance, expected);
    }

    #[test]
    fn external_crate_with_direct_ffi_prefix_fails() {
        for name in ["ffi_externo", "ffi-externo", "FFI-externo"] {
            let direct = graph_valid().with_dependency("domain", name, Normal);
            assert_eq!(messages_in(&direct, "domain").len(), 1);
            let through = graph_valid()
                .with_dependency("domain", "between", Normal)
                .with_dependency("between", name, Normal);
            assert_eq!(messages_in(&through, "domain").len(), 1);
        }
    }

    #[test]
    fn development_build_is_not_counted() {
        let object_graph = graph_valid()
            .with_dependency("domain", "tokio", Development)
            .with_dependency("domain", "zbus", Development);
        assert_eq!(messages_of(&object_graph), Vec::<String>::new());
    }

    #[test]
    fn compile_time_usage_counts_toward_forbidden_list() {
        let object_graph = graph_valid().with_dependency("application_layer", "clap", Compilation);
        assert_eq!(
            messages_of(&object_graph),
            [
                "sobra la dependencia clap en application_layer: la capa aplicacion no puede depender de clap, que está en la lista prohibida"
            ]
        );
    }

    #[test]
    fn d02_reaches_build_dependencies_and_their_transitive_dependencies() {
        let object_graph = graph_valid()
            .with_dependency("infrastructure_dbus", "tokio", Compilation)
            .with_dependency("startup_layer", "generador_externo", Compilation)
            .with_dependency("generador_externo", "smol", Normal);
        assert_eq!(messages_in(&object_graph, "infrastructure_dbus").len(), 1);
        let startup_layer = messages_in(&object_graph, "startup_layer");
        assert_eq!(startup_layer.len(), 1);
        assert!(startup_layer[0].contains("camino: startup_layer -> generador_externo -> smol"));
    }

    #[test]
    fn hyphenated_and_underscored_names_are_equivalent() {
        let object_graph = graph_valid()
            .with_dependency("domain", "async_std", Normal)
            .with_dependency("messages", "Async-IO", Normal);
        assert_eq!(messages_in(&object_graph, "domain").len(), 1);
        assert_eq!(messages_in(&object_graph, "messages").len(), 1);
    }

    #[test]
    fn d02_forbids_runtimes_in_every_production_crate() {
        for runtime in RUNTIMES_ASYNCHRONOUS {
            let object_graph =
                graph_valid().with_dependency("infrastructure_dbus", runtime, Normal);
            assert_eq!(
                messages_of(&object_graph),
                [format!(
                    "sobra la dependencia {runtime} en infrastructure_dbus: ningún crate de \
                     producción puede depender de {runtime}, un runtime asíncrono (decisión d02)"
                )]
            );
        }
    }

    #[test]
    fn d02_also_covers_transitive_dependencies() {
        let object_graph = graph_valid().with_dependency("startup_layer", "zbus", Normal);
        assert_eq!(
            messages_of(&object_graph),
            [
                "sobra la dependencia tokio en startup_layer: ningún crate de producción puede depender \
              de tokio, un runtime asíncrono (decisión d02) (camino: startup_layer -> zbus -> tokio)"
            ]
        );
    }

    #[test]
    fn d02_allows_runtimes_only_for_development() {
        let object_graph = graph_valid()
            .with_dependency("infrastructure_dbus", "tokio", Development)
            .with_dependency("startup_layer", "smol", Development);
        assert_eq!(messages_of(&object_graph), Vec::<String>::new());
    }

    #[test]
    fn d02_does_not_apply_to_test_crates() {
        let object_graph = graph_valid()
            .with_own("architecture_tests")
            .with_dependency("architecture_tests", "tokio", Normal)
            .with_dependency("end_to_end_tests", "async-std", Normal);
        assert_eq!(messages_of(&object_graph), Vec::<String>::new());
    }

    #[test]
    fn d02_reaches_a_crate_without_a_layer_because_it_is_of_production() {
        let object_graph = graph_valid()
            .with_own("sin_capa")
            .with_dependency("sin_capa", "tokio", Normal);
        assert_eq!(messages_of(&object_graph).len(), 1);
    }

    #[test]
    fn internal_runtime_layer_is_reported_once() {
        let object_graph = graph_valid().with_dependency("domain", "tokio", Normal);
        assert_eq!(messages_in(&object_graph, "domain").len(), 1);
    }

    #[test]
    fn zbus_and_clap_are_allowed_outside_internal_layers() {
        let object_graph = graph_valid()
            .with_dependency("infrastructure_dbus", "zbus", Normal)
            .with_dependency("startup_layer", "clap", Normal);
        // zbus pulls in tokio in this fake graph: that does fail under d02, but zbus and clap
        // themselves do not
        let messages = messages_of(&object_graph);
        assert!(
            messages
                .iter()
                .all(|correspondence| !correspondence.contains("dependencia zbus"))
        );
        assert!(
            messages
                .iter()
                .all(|correspondence| !correspondence.contains("dependencia clap"))
        );
    }
}
