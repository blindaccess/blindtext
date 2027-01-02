//! gathers the graph checks and gives the final text: all failures, one per line.

use crate::forbidden::check_forbidden;
use crate::layers::check_layers;
use crate::mentions::check_mentions;
use crate::model::GraphCrates;
use crate::policy_unsafe::check_unsafe;
use crate::source_items::FileSource;
use crate::violations::Violation;

/// all failures seen in the dependency graph: layers, and the forbidden list under d02.
#[must_use]
pub fn verify_graph(object_graph: &GraphCrates) -> Vec<Violation> {
    let mut violations = check_layers(object_graph);
    violations.extend(check_forbidden(object_graph));
    violations.sort();
    violations.dedup();
    violations
}

/// all failures seen in a crate's code: names of other crates, `unsafe` and attributes.
#[must_use]
pub fn verify_code(
    origin_state: &str,
    owned_items: &[&str],
    files: &[FileSource],
) -> Vec<Violation> {
    let mut violations = check_mentions(origin_state, owned_items, files);
    violations.extend(check_unsafe(origin_state, files));
    violations.sort();
    violations.dedup();
    violations
}

/// one failure per line, without stopping at the first. Empty if there are no failures.
#[must_use]
pub fn format_output(violations: &[Violation]) -> String {
    violations
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::layers::Layer;
    use crate::model::TypeDependency::{Compilation, Normal};
    use crate::violations::{Provenance, ReasonProhibition};

    fn graph_valid() -> GraphCrates {
        GraphCrates::new()
            .with_own("domain")
            .with_own("application_layer")
            .with_own("infrastructure_speech")
            .with_own("infrastructure_audio")
            .with_own("ffi_linux")
            .with_own("ffi_espeak")
            .with_dependency("application_layer", "domain", Normal)
            .with_dependency("infrastructure_speech", "application_layer", Normal)
            .with_dependency("infrastructure_speech", "ffi_espeak", Normal)
    }

    #[test]
    fn failure_list_is_empty_when_no_failures() {
        let violations = verify_graph(&graph_valid());
        assert_eq!(violations, []);
        assert_eq!(format_output(&violations), "");
    }

    #[test]
    fn error_is_one_line_without_trailing_newline() {
        let object_graph = GraphCrates::new()
            .with_own("domain")
            .with_own("infrastructure_speech")
            .with_dependency("domain", "infrastructure_speech", Normal);
        assert_eq!(
            format_output(&verify_graph(&object_graph)),
            "sobra la dependencia infrastructure_speech en domain: la capa dominio no puede \
             depender de la capa infraestructura"
        );
    }

    #[test]
    fn lists_each_failure_on_its_own_line_in_stable_order() {
        let object_graph = graph_valid()
            .with_own("sin_capa")
            .with_dependency("infrastructure_speech", "infrastructure_audio", Normal)
            .with_dependency("application_layer", "ffi_linux", Compilation)
            .with_dependency("domain", "tokio", Normal)
            .with_dependency("infrastructure_audio", "smol", Normal);
        let anticipated = "\
el crate sin_capa no tiene capa asignada: agregalo a la tabla de capas de pruebas_arquitectura y decidí su capa antes de usarlo
sobra la dependencia de compilación ffi_linux en application_layer: la capa aplicacion no puede depender de la capa ffi
sobra la dependencia infrastructure_audio en infrastructure_speech: la capa infraestructura no puede depender de otra infraestructura, salvo los pares de EXCEPTIONS_BETWEEN_INFRASTRUCTURES
sobra la dependencia tokio en application_layer: la capa aplicacion no puede depender de tokio, que está en la lista prohibida (camino: application_layer -> domain -> tokio)
sobra la dependencia tokio en domain: la capa dominio no puede depender de tokio, que está en la lista prohibida
sobra la dependencia smol en infrastructure_audio: ningún crate de producción puede depender de smol, un runtime asíncrono (decisión d02)
sobra la dependencia smol en infrastructure_speech: ningún crate de producción puede depender de smol, un runtime asíncrono (decisión d02) (camino: infrastructure_speech -> infrastructure_audio -> smol)
sobra la dependencia tokio en infrastructure_speech: ningún crate de producción puede depender de tokio, un runtime asíncrono (decisión d02) (camino: infrastructure_speech -> application_layer -> domain -> tokio)";
        let report = format_output(&verify_graph(&object_graph));
        assert_eq!(report, anticipated);
        assert_eq!(report.lines().count(), 8);
        assert_eq!(report, format_output(&verify_graph(&object_graph)));
    }

    fn root(contents_value: &str) -> FileSource {
        FileSource {
            file_path: "crates/domain/src/lib.rs".to_owned(),
            contents_value: contents_value.to_owned(),
            is_root: true,
        }
    }

    #[test]
    fn valid_code_has_no_failures() {
        let files = [root("#![forbid(unsafe_code)]\nuse std::fmt;\n")];
        assert_eq!(verify_code("domain", &["domain", "messages"], &files), []);
    }

    #[test]
    fn code_reports_every_failure() {
        let files = [root("use messages::A;\nfn f() { unsafe {} }\n")];
        let report = format_output(&verify_code("domain", &["domain", "messages"], &files));
        assert_eq!(
            report,
            "sobra la dependencia messages en domain: la capa dominio no puede depender de la capa mensajes (nombrado en crates/domain/src/lib.rs:1)
sobra la palabra unsafe en domain (crates/domain/src/lib.rs:2): solo concurrencia y los crates ffi_* pueden contener código unsafe
falta #![forbid(unsafe_code)] en crates/domain/src/lib.rs: el crate domain no puede tener código unsafe"
        );
    }

    #[test]
    fn all_variant_messages_are_lowercase() {
        let usage_examples = [
            Violation::CrateWithoutLayer {
                object_name: "sin_capa".to_owned(),
            },
            Violation::LayerNoAllowed {
                origin_state: "domain".to_owned(),
                destination: "infrastructure_speech".to_owned(),
                layer_source: Layer::Domain,
                layer_destination: Layer::Infrastructure,
                provenance: Provenance::TextContent {
                    file_path: "crates/domain/src/lib.rs".to_owned(),
                    text_line: 7,
                },
            },
            Violation::DependencyForbidden {
                origin_state: "domain".to_owned(),
                barred: "tokio".to_owned(),
                pathway: ["domain", "zbus", "tokio"].map(str::to_owned).to_vec(),
                explanation: ReasonProhibition::LayerInternal(Layer::Domain),
            },
            Violation::DependencyForbidden {
                origin_state: "startup_layer".to_owned(),
                barred: "smol".to_owned(),
                pathway: ["startup_layer", "smol"].map(str::to_owned).to_vec(),
                explanation: ReasonProhibition::RuntimeAsynchronous,
            },
            Violation::UnsafeInCrateSafe {
                object_name: "domain".to_owned(),
                file_path: "crates/domain/src/lib.rs".to_owned(),
                text_line: 2,
            },
            Violation::MissingAttribute {
                object_name: "domain".to_owned(),
                file_path: "crates/domain/src/lib.rs".to_owned(),
                attribute_field: crate::violations::AttributeRequired::ForbidUnsafeCode,
            },
        ];
        for demonstration_sample in usage_examples {
            let correspondence = demonstration_sample.to_string();
            assert_eq!(
                correspondence,
                correspondence.to_lowercase(),
                "{correspondence}"
            );
        }
    }

    #[test]
    fn each_dependency_error_names_the_unused_dependency_and_layer_path() {
        let object_graph = graph_valid()
            .with_dependency("domain", "infrastructure_speech", Normal)
            .with_dependency("application_layer", "ffi_linux", Normal)
            .with_dependency("infrastructure_speech", "infrastructure_audio", Normal);
        let messages: Vec<_> = verify_graph(&object_graph)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert!(messages.len() >= 3, "{messages:?}");
        for (from, to) in [
            ("domain", "infrastructure_speech"),
            ("application_layer", "ffi_linux"),
            ("infrastructure_speech", "infrastructure_audio"),
        ] {
            let of_pair = format!("sobra la dependencia {to} en {from}");
            let found = messages.iter().filter(|text| text.contains(&of_pair));
            assert_eq!(found.count(), 1, "{of_pair}: {messages:?}");
        }
        for correspondence in messages {
            assert!(
                correspondence.starts_with("sobra la dependencia "),
                "{correspondence}"
            );
            assert!(correspondence.contains(": la capa "), "{correspondence}");
            assert!(
                correspondence.contains("no puede depender de"),
                "{correspondence}"
            );
        }
    }
}
