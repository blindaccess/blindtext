//! layer table and allowed arrows. Source of truth: `docs/arquitectura.md`, dependency rules.

use std::fmt;

use crate::model::{GraphCrates, TypeDependency};
use crate::violations::{Provenance, Violation};

/// layer a crate belongs to. Standalone crates have their own layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Layer {
    Concurrency,
    Domain,
    Mirror,
    Messages,
    ApplicationInstance,
    Ffi,
    Infrastructure,
    Presentation,
    Startup,
    CaptureKeyboard,
    BenchmarkLatency,
    GeneratorInterfaces,
    TestsArchitecture,
    TestsExtremeTOExtreme,
}

/// The name of each layer in the messages.
const NAMES: [(Layer, &str); 14] = [
    (Layer::Concurrency, "concurrencia"),
    (Layer::Domain, "dominio"),
    (Layer::Mirror, "espejo"),
    (Layer::Messages, "mensajes"),
    (Layer::ApplicationInstance, "aplicacion"),
    (Layer::Ffi, "ffi"),
    (Layer::Infrastructure, "infraestructura"),
    (Layer::Presentation, "presentacion"),
    (Layer::Startup, "arranque"),
    (Layer::CaptureKeyboard, "captura_teclado"),
    (Layer::BenchmarkLatency, "banco_latencia"),
    (Layer::GeneratorInterfaces, "generador_interfaces"),
    (Layer::TestsArchitecture, "pruebas_arquitectura"),
    (Layer::TestsExtremeTOExtreme, "pruebas_extremo_a_extremo"),
];

impl Layer {
    /// layer name in messages: the crate's name if unique, or the family prefix.
    #[must_use]
    pub fn object_name(self) -> &'static str {
        NAMES
            .iter()
            .find_map(|(layer, name)| (*layer == self).then_some(*name))
            .unwrap_or("sin nombre")
    }

    /// test crates may name any own crate, because in development they have no limit.
    #[must_use]
    pub fn is_of_test(self) -> bool {
        matches!(self, Self::TestsArchitecture | Self::TestsExtremeTOExtreme)
    }
}

impl fmt::Display for Layer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.object_name())
    }
}

/// whom a layer may name: a whole layer or a specific crate.
#[derive(Clone, Copy)]
enum Permission {
    Layer(Layer),
    Crate(&'static str),
}

/// the only infrastructure that may rely on another: `(origin_state, destination)`.
const EXCEPTIONS_BETWEEN_INFRASTRUCTURES: [(&str, &str); 4] = [
    ("infrastructure_atspi", "infrastructure_dbus"),
    ("infrastructure_wayland", "infrastructure_dbus"),
    // it joins the engine that speaks with the output that sounds
    ("infrastructure_voice_output", "infrastructure_audio"),
    ("infrastructure_voice_output", "infrastructure_speech"),
];

/// links of each infrastructure; they are shared only when both technologies use them.
const LINKS_FFI: [(&str, &str); 18] = [
    // `dlopen` to detect inference libraries without linking them (f13.005)
    ("infrastructure_acceleration", "ffi_linux"),
    // test only: the reservation counter of the focus batch (f11.031)
    ("infrastructure_atspi", "ffi_linux"),
    ("infrastructure_audio", "ffi_pipewire"),
    ("infrastructure_audio", "ffi_alsa"),
    ("infrastructure_audio", "ffi_linux"),
    // The files of the user are opened without waiting and checked once open.
    ("infrastructure_config", "ffi_linux"),
    ("infrastructure_dbus", "ffi_linux"),
    ("infrastructure_input", "ffi_linux"),
    ("infrastructure_input", "ffi_xkbcommon"),
    ("infrastructure_system", "ffi_linux"),
    ("infrastructure_voice_output", "ffi_pipewire"),
    ("infrastructure_wayland", "ffi_linux"),
    ("infrastructure_wayland", "ffi_xkbcommon"),
    ("infrastructure_speech", "ffi_onnxruntime"),
    ("infrastructure_speech", "ffi_espeak"),
    ("infrastructure_speech", "ffi_rhvoice"),
    ("infrastructure_speech", "ffi_rubberband"),
    // The files of a voice, as those of the preferences.
    ("infrastructure_speech", "ffi_linux"),
];

/// production crates that exist on their own, one per layer.
const CRATES_UNIQUE: [(&str, Layer); 12] = [
    ("concurrency", Layer::Concurrency),
    ("domain", Layer::Domain),
    ("accessible_mirror", Layer::Mirror),
    ("messages", Layer::Messages),
    ("application_layer", Layer::ApplicationInstance),
    ("reader_loop", Layer::Presentation),
    ("startup_layer", Layer::Startup),
    ("keyboard_capture", Layer::CaptureKeyboard),
    ("latency_benchmark", Layer::BenchmarkLatency),
    ("interface_generator", Layer::GeneratorInterfaces),
    ("architecture_tests", Layer::TestsArchitecture),
    ("end_to_end_tests", Layer::TestsExtremeTOExtreme),
];

/// layer of a crate, or `None` if nobody decided its layer.
#[must_use]
pub fn layer_of(object_name: &str) -> Option<Layer> {
    if let Some((_, layer)) = CRATES_UNIQUE
        .iter()
        .find(|(unique, _)| *unique == object_name)
    {
        return Some(*layer);
    }
    if object_name.starts_with("ffi_") {
        return Some(Layer::Ffi);
    }
    if object_name.starts_with("infrastructure_") || object_name.starts_with("infraestructura_") {
        return Some(Layer::Infrastructure);
    }
    None
}

/// what each layer may name in normal and build dependencies.
fn privileges(layer: Layer) -> &'static [Permission] {
    use Permission::{Crate, Layer as OfLayer};
    match layer {
        Layer::Concurrency
        | Layer::Domain
        | Layer::Ffi
        | Layer::GeneratorInterfaces
        | Layer::TestsArchitecture
        | Layer::TestsExtremeTOExtreme => &[],
        // the copy in memory of what the applications say knows nothing of how they say it
        Layer::Mirror | Layer::Messages => &[OfLayer(Layer::Domain)],
        Layer::ApplicationInstance => &[
            OfLayer(Layer::Domain),
            OfLayer(Layer::Mirror),
            OfLayer(Layer::Messages),
            OfLayer(Layer::Concurrency),
        ],
        Layer::Infrastructure => &[
            OfLayer(Layer::ApplicationInstance),
            OfLayer(Layer::Domain),
            OfLayer(Layer::Mirror),
            OfLayer(Layer::Concurrency),
        ],
        // The loop still names some adapters by itself. `tests/reader_loop.rs` only lets that go down.
        Layer::Presentation => &[
            OfLayer(Layer::Concurrency),
            OfLayer(Layer::Domain),
            OfLayer(Layer::Mirror),
            OfLayer(Layer::Messages),
            OfLayer(Layer::ApplicationInstance),
            OfLayer(Layer::Infrastructure),
            OfLayer(Layer::Ffi),
        ],
        // everything except the test crates, banco_latencia, captura_teclado and
        // generador_interfaces
        Layer::Startup => &[
            OfLayer(Layer::Concurrency),
            OfLayer(Layer::Domain),
            OfLayer(Layer::Mirror),
            OfLayer(Layer::Messages),
            OfLayer(Layer::ApplicationInstance),
            OfLayer(Layer::Infrastructure),
            OfLayer(Layer::Presentation),
            OfLayer(Layer::Ffi),
        ],
        // binary with sensitive permissions: only the link with the kernel
        Layer::CaptureKeyboard => &[Crate("ffi_linux")],
        Layer::BenchmarkLatency => &[Crate("concurrency"), Crate("ffi_linux")],
    }
}

/// `true` if `origin_state` may name `destination`. Also false if either has no layer.
#[must_use]
pub fn dependency_allowed(origin_state: &str, destination: &str) -> bool {
    let (Some(layer_source), Some(layer_destination)) =
        (layer_of(origin_state), layer_of(destination))
    else {
        return false;
    };
    if layer_source == Layer::Infrastructure && layer_destination == Layer::Ffi {
        return LINKS_FFI.contains(&(origin_state, destination));
    }
    if EXCEPTIONS_BETWEEN_INFRASTRUCTURES.contains(&(origin_state, destination)) {
        return true;
    }
    privileges(layer_source)
        .iter()
        .any(|permission| match *permission {
            Permission::Layer(layer) => layer == layer_destination,
            Permission::Crate(object_name) => object_name == destination,
        })
}

/// evaluates an arrow between own crates. `None` if it is valid or if either of the two has no
/// layer (that case is reported by [`check_layers`] as a crate without a layer).
#[must_use]
pub fn evaluate_dependency(
    origin_state: &str,
    destination: &str,
    provenance: Provenance,
) -> Option<Violation> {
    let (layer_source, layer_destination) = (layer_of(origin_state)?, layer_of(destination)?);
    if dependency_allowed(origin_state, destination) {
        return None;
    }
    Some(Violation::LayerNoAllowed {
        origin_state: origin_state.to_owned(),
        destination: destination.to_owned(),
        layer_source,
        layer_destination,
        provenance,
    })
}

/// checks all normal and build dependencies between own crates, and that each own crate has a
/// layer. Development dependencies are not checked.
#[must_use]
pub fn check_layers(object_graph: &GraphCrates) -> Vec<Violation> {
    let mut violations = Vec::new();
    for origin_state in object_graph.names_own() {
        if layer_of(origin_state).is_none() {
            violations.push(Violation::CrateWithoutLayer {
                object_name: origin_state.to_owned(),
            });
            continue;
        }
        for dependency in object_graph.requirements(origin_state) {
            if dependency.value_type == TypeDependency::Development
                || !object_graph.is_own(&dependency.destination)
            {
                continue;
            }
            violations.extend(evaluate_dependency(
                origin_state,
                &dependency.destination,
                Provenance::Manifest(dependency.value_type),
            ));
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

    /// the crates of the workspace.
    const ALL_MASCULINE: [&str; 30] = [
        "concurrency",
        "domain",
        "messages",
        "accessible_mirror",
        "application_layer",
        "reader_loop",
        "infrastructure_voice_output",
        "infrastructure_dbus",
        "infrastructure_atspi",
        "infrastructure_wayland",
        "infrastructure_input",
        "infrastructure_audio",
        "infrastructure_speech",
        "infrastructure_acceleration",
        "infrastructure_system",
        "infrastructure_config",
        "ffi_linux",
        "ffi_xkbcommon",
        "ffi_onnxruntime",
        "ffi_pipewire",
        "ffi_alsa",
        "ffi_espeak",
        "ffi_rhvoice",
        "ffi_rubberband",
        "startup_layer",
        "keyboard_capture",
        "interface_generator",
        "latency_benchmark",
        "architecture_tests",
        "end_to_end_tests",
    ];

    fn graph_with_all() -> GraphCrates {
        ALL_MASCULINE
            .iter()
            .fold(GraphCrates::new(), |object_graph, object_name| {
                object_graph.with_own(object_name)
            })
    }

    /// valid graph that uses each type of allowed arrow at least once.
    fn graph_valid() -> GraphCrates {
        let arrows = [
            ("messages", "domain"),
            ("application_layer", "domain"),
            ("application_layer", "messages"),
            ("application_layer", "concurrency"),
            ("infrastructure_dbus", "concurrency"),
            ("infrastructure_dbus", "ffi_linux"),
            ("infrastructure_voice_output", "ffi_pipewire"),
            ("infrastructure_wayland", "ffi_linux"),
            ("infrastructure_atspi", "application_layer"),
            ("infrastructure_atspi", "domain"),
            ("infrastructure_atspi", "infrastructure_dbus"),
            ("infrastructure_wayland", "infrastructure_dbus"),
            ("infrastructure_audio", "ffi_pipewire"),
            ("infrastructure_audio", "ffi_alsa"),
            ("startup_layer", "infrastructure_speech"),
            ("startup_layer", "ffi_linux"),
            ("startup_layer", "concurrency"),
            ("keyboard_capture", "ffi_linux"),
            ("latency_benchmark", "concurrency"),
            ("latency_benchmark", "ffi_linux"),
        ];
        let mut object_graph = arrows.iter().fold(
            graph_with_all(),
            |object_graph, (origin_state, destination)| {
                object_graph.with_dependency(origin_state, destination, Normal)
            },
        );
        // an arrow whose crate is not own would not be looked at
        for name in arrows.iter().flat_map(|(from, to)| [from, to]) {
            assert!(object_graph.is_own(name), "{name}");
        }
        // in development, test crates and any crate may depend on whatever they need
        for destination in ALL_MASCULINE {
            object_graph.add_dependency("end_to_end_tests", destination, Development);
        }
        object_graph.add_dependency("domain", "architecture_tests", Development);
        object_graph
    }

    fn messages_of(object_graph: &GraphCrates) -> Vec<String> {
        check_layers(object_graph)
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    fn with_arrow(
        origin_state: &str,
        destination: &str,
        value_type: TypeDependency,
    ) -> Vec<String> {
        messages_of(&graph_valid().with_dependency(origin_state, destination, value_type))
    }

    // The output of the voice joins the engine with the sound, and only through the library that it has.
    #[test]
    fn the_output_of_the_voice_is_also_checked() {
        let origin = "infrastructure_voice_output";
        assert_eq!(with_arrow(origin, "ffi_alsa", Normal).len(), 1);
    }

    #[test]
    fn valid_case_has_no_violations() {
        assert_eq!(messages_of(&graph_valid()), Vec::<String>::new());
    }

    #[test]
    fn all_workspace_crates_have_a_layer() {
        for object_name in ALL_MASCULINE {
            assert!(
                layer_of(object_name).is_some(),
                "{object_name} no tiene capa"
            );
        }
    }

    #[test]
    fn domain_and_concurrency_use_no_project_crates() {
        for origin_state in ["domain", "concurrency"] {
            for destination in ALL_MASCULINE
                .iter()
                .filter(|destination| **destination != origin_state)
            {
                assert!(
                    !dependency_allowed(origin_state, destination),
                    "{origin_state} no debe depender de {destination}"
                );
            }
        }
        assert_eq!(
            with_arrow("domain", "infrastructure_speech", Normal),
            [
                "sobra la dependencia infrastructure_speech en domain: la capa dominio no puede depender de la capa infraestructura"
            ]
        );
    }

    #[test]
    fn messages_depend_only_on_domain() {
        assert!(dependency_allowed("messages", "domain"));
        for destination in ["application_layer", "concurrency", "ffi_linux"] {
            assert!(
                !dependency_allowed("messages", destination),
                "{destination}"
            );
        }
    }

    #[test]
    fn application_does_not_depend_on_ffi_infrastructure_or_startup() {
        for destination in ["ffi_linux", "infrastructure_speech", "startup_layer"] {
            assert!(
                !dependency_allowed("application_layer", destination),
                "{destination}"
            );
        }
        assert_eq!(
            with_arrow("application_layer", "ffi_linux", Normal),
            [
                "sobra la dependencia ffi_linux en application_layer: la capa aplicacion no puede depender de la capa ffi"
            ]
        );
    }

    #[test]
    fn ffi_does_not_depend_on_project_crates() {
        assert!(!dependency_allowed("ffi_linux", "concurrency"));
        assert_eq!(
            with_arrow("ffi_alsa", "ffi_linux", Normal),
            [
                "sobra la dependencia ffi_linux en ffi_alsa: la capa ffi no puede depender de otro crate de la capa ffi"
            ]
        );
    }

    #[test]
    fn infrastructures_are_independent_except_for_the_table() {
        assert_eq!(
            with_arrow("infrastructure_speech", "infrastructure_audio", Normal),
            [
                "sobra la dependencia infrastructure_audio en infrastructure_speech: la capa infraestructura no puede depender de otra infraestructura, salvo los pares de EXCEPTIONS_BETWEEN_INFRASTRUCTURES"
            ]
        );
        assert!(dependency_allowed(
            "infrastructure_atspi",
            "infrastructure_dbus"
        ));
        assert!(dependency_allowed(
            "infrastructure_wayland",
            "infrastructure_dbus"
        ));
        // the output of the voice joins two of them, and no other
        for (destination, is_allowed) in [
            ("infrastructure_audio", true),
            ("infrastructure_speech", true),
            ("infrastructure_dbus", false),
        ] {
            let origin_state = "infrastructure_voice_output";
            assert_eq!(dependency_allowed(origin_state, destination), is_allowed);
            let found = with_arrow(origin_state, destination, Normal);
            assert_eq!(found.is_empty(), is_allowed, "{found:?}");
        }
        // the exception toward dbus is only for those two
        assert!(!dependency_allowed(
            "infrastructure_atspi",
            "infrastructure_wayland"
        ));
        assert!(!dependency_allowed(
            "infrastructure_dbus",
            "infrastructure_atspi"
        ));
        assert!(!dependency_allowed(
            "infrastructure_speech",
            "infrastructure_dbus"
        ));
    }

    #[test]
    fn infrastructure_allows_only_its_ffi_links() {
        for (origin_state, unrelated) in [
            ("infrastructure_audio", "ffi_onnxruntime"),
            ("infrastructure_dbus", "ffi_pipewire"),
            ("infrastructure_config", "ffi_espeak"),
            ("infrastructure_acceleration", "ffi_espeak"),
        ] {
            assert!(
                !dependency_allowed(origin_state, unrelated),
                "{origin_state} -> {unrelated}"
            );
            assert_eq!(with_arrow(origin_state, unrelated, Normal).len(), 1);
            assert_eq!(with_arrow(origin_state, unrelated, Compilation).len(), 1);
        }
        for (origin_state, own) in [
            ("infrastructure_audio", "ffi_pipewire"),
            ("infrastructure_audio", "ffi_linux"),
            ("infrastructure_speech", "ffi_onnxruntime"),
            ("infrastructure_acceleration", "ffi_linux"),
            ("infrastructure_speech", "ffi_rhvoice"),
            ("infrastructure_dbus", "ffi_linux"),
            ("infrastructure_voice_output", "ffi_pipewire"),
            ("infrastructure_wayland", "ffi_linux"),
        ] {
            assert!(
                dependency_allowed(origin_state, own),
                "{origin_state} -> {own}"
            );
        }
    }

    #[test]
    fn infrastructure_does_not_depend_on_messages_or_startup() {
        assert_eq!(
            with_arrow("infrastructure_speech", "messages", Normal),
            [
                "sobra la dependencia messages en infrastructure_speech: la capa infraestructura no puede depender de la capa mensajes"
            ]
        );
        assert!(!dependency_allowed(
            "infrastructure_speech",
            "startup_layer"
        ));
    }

    #[test]
    fn startup_checks_all_dependencies_except_separate_binaries_and_tests() {
        for destination in ALL_MASCULINE {
            let excluded = matches!(
                destination,
                "startup_layer"
                    | "keyboard_capture"
                    | "latency_benchmark"
                    | "interface_generator"
                    | "architecture_tests"
                    | "end_to_end_tests"
            );
            assert_eq!(
                dependency_allowed("startup_layer", destination),
                !excluded,
                "startup_layer -> {destination}"
            );
        }
        assert_eq!(
            with_arrow("startup_layer", "keyboard_capture", Normal),
            [
                "sobra la dependencia keyboard_capture en startup_layer: la capa arranque no puede depender de la capa captura_teclado"
            ]
        );
    }

    #[test]
    fn keyboard_capture_depends_only_on_linux_ffi() {
        for destination in ALL_MASCULINE {
            assert_eq!(
                dependency_allowed("keyboard_capture", destination),
                destination == "ffi_linux",
                "keyboard_capture -> {destination}"
            );
        }
    }

    #[test]
    fn latency_benchmark_uses_only_concurrency_and_linux_ffi() {
        for destination in ALL_MASCULINE {
            assert_eq!(
                dependency_allowed("latency_benchmark", destination),
                destination == "concurrency" || destination == "ffi_linux",
                "latency_benchmark -> {destination}"
            );
        }
    }

    #[test]
    fn generator_and_tests_have_no_normal_build_dependencies() {
        for origin_state in [
            "interface_generator",
            "architecture_tests",
            "end_to_end_tests",
        ] {
            for destination in ALL_MASCULINE {
                assert!(
                    !dependency_allowed(origin_state, destination),
                    "{origin_state} -> {destination}"
                );
            }
        }
        assert_eq!(
            with_arrow("architecture_tests", "domain", Normal),
            [
                "sobra la dependencia domain en architecture_tests: la capa pruebas_arquitectura no puede depender de la capa dominio"
            ]
        );
    }

    #[test]
    fn development_dependencies_are_not_checked() {
        assert_eq!(
            with_arrow("domain", "infrastructure_speech", Development),
            Vec::<String>::new()
        );
        assert_eq!(
            with_arrow("application_layer", "startup_layer", Development),
            Vec::<String>::new()
        );
    }

    #[test]
    fn checks_are_enabled_during_compilation() {
        assert_eq!(
            with_arrow("domain", "infrastructure_speech", Compilation),
            [
                "sobra la dependencia de compilación infrastructure_speech en domain: la capa dominio no puede depender de la capa infraestructura"
            ]
        );
    }

    #[test]
    fn crate_without_layer_is_an_architecture_failure() {
        let object_graph = graph_valid().with_own("sin_capa");
        assert_eq!(
            messages_of(&object_graph),
            [
                "el crate sin_capa no tiene capa asignada: agregalo a la tabla de capas de pruebas_arquitectura y decidí su capa antes de usarlo"
            ]
        );
    }

    #[test]
    fn layerless_crate_does_not_trigger_arrows_that_reference_it() {
        let object_graph = graph_valid().with_dependency("domain", "sin_capa", Normal);
        // the origin has a layer and the destination does not: only the crate without a layer is
        // reported
        let object_graph = object_graph.with_own("sin_capa");
        assert_eq!(messages_of(&object_graph).len(), 1);
    }

    #[test]
    fn external_crate_dependencies_are_not_checked_here() {
        let object_graph = graph_valid().with_dependency("domain", "serde", Normal);
        assert_eq!(messages_of(&object_graph), Vec::<String>::new());
    }

    #[test]
    fn lists_all_failures_in_stable_order() {
        let object_graph = graph_valid()
            .with_dependency("domain", "infrastructure_speech", Normal)
            .with_dependency("application_layer", "ffi_linux", Normal)
            .with_dependency("infrastructure_speech", "infrastructure_audio", Normal);
        let expected = [
            ("application_layer", "ffi_linux"),
            ("domain", "infrastructure_speech"),
            ("infrastructure_speech", "infrastructure_audio"),
        ];
        let reversed = graph_valid()
            .with_dependency("infrastructure_speech", "infrastructure_audio", Normal)
            .with_dependency("application_layer", "ffi_linux", Normal)
            .with_dependency("domain", "infrastructure_speech", Normal);
        for graph in [object_graph, reversed] {
            let messages = messages_of(&graph);
            assert_eq!(messages.len(), expected.len(), "{messages:?}");
            for (message, (from, to)) in messages.iter().zip(expected) {
                assert!(message.contains(from) && message.contains(to), "{message}");
            }
        }
    }
}
