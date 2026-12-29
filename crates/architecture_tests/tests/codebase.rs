//! tests against the real repository: they run `cargo metadata` from the workspace root.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use architecture_tests::forbidden::check_forbidden;
use architecture_tests::layers::check_layers;
use architecture_tests::mentions::check_mentions;
use architecture_tests::model::{GraphCrates, TypeDependency};
use architecture_tests::policy_unsafe::check_unsafe;
use architecture_tests::reading::{ErrorCargoMetadata, execute_cargo_metadata, read_graph};
use architecture_tests::report::{format_output, verify_code, verify_graph};
use architecture_tests::source_items::{FileSource, read_sources};

/// cargo binary running the tests.
fn binary_cargo() -> OsString {
    std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"))
}

/// workspace root, two folders above this crate (`crates/pruebas_arquitectura`).
fn root_of_workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap_or_else(|| panic!("el crate debe vivir en crates/architecture_tests"))
        .to_path_buf()
}

/// the graph is read only once per test run.
fn graph_of_repository() -> &'static GraphCrates {
    static GRAPH: OnceLock<Result<GraphCrates, String>> = OnceLock::new();
    GRAPH
        .get_or_init(|| {
            read_graph(&binary_cargo(), &root_of_workspace()).map_err(|error| error.to_string())
        })
        .as_ref()
        .unwrap_or_else(|error| panic!("{error}"))
}

#[test]
fn finds_all_the_owned_crates() {
    let object_graph = graph_of_repository();
    let names: Vec<_> = object_graph.names_own().collect();
    assert_eq!(names.len(), 30, "crates propios encontrados: {names:?}");
    for anticipated in [
        "domain",
        "accessible_mirror",
        "application_layer",
        "infrastructure_voice_output",
        "reader_loop",
        "startup_layer",
        "ffi_linux",
        "ffi_rhvoice",
        "architecture_tests",
    ] {
        assert!(names.contains(&anticipated), "falta el crate {anticipated}");
    }
}

#[test]
fn distinguishes_owned_and_external_dependencies() {
    let object_graph = graph_of_repository();
    assert!(!object_graph.is_own("serde_json"));
    let external_entity = object_graph
        .requirements("architecture_tests")
        .find(|dependency| dependency.destination == "serde_json")
        .expect("architecture_tests depende de serde_json");
    assert_eq!(external_entity.value_type, TypeDependency::Normal);
}

#[test]
fn collects_owned_dependencies_with_their_types() {
    let object_graph = graph_of_repository();
    let of_messages: Vec<_> = object_graph
        .requirements("messages")
        .map(|dependency| (dependency.destination.as_str(), dependency.value_type))
        .collect();
    assert_eq!(
        of_messages,
        [
            ("domain", TypeDependency::Normal),
            ("unicode-segmentation", TypeDependency::Normal),
        ]
    );
}

#[test]
fn includes_normal_transitive_dependencies() {
    let object_graph = graph_of_repository();
    let reached_items: Vec<_> = object_graph
        .reachable_normal("architecture_tests")
        .into_iter()
        .map(|reached| reached.object_name)
        .collect();
    // serde_json brings itoa, memchr and serde_core
    assert!(reached_items.contains(&"serde_json".to_owned()));
    assert!(
        reached_items.contains(&"itoa".to_owned()),
        "alcanzados: {reached_items:?}"
    );
}

#[test]
fn failed_cargo_command_reports_clear_error() {
    // a folder with its own broken manifest, wherever the temporary folder is
    let name = format!("broken-manifest-{}", std::process::id());
    let folder = std::env::temp_dir().join(&name);
    std::fs::create_dir_all(&folder).expect("a new folder");
    std::fs::write(folder.join("Cargo.toml"), "[package]\n").expect("a manifest");
    let outcome = execute_cargo_metadata(&binary_cargo(), &folder);
    std::fs::remove_dir_all(&folder).expect("the folder goes away");
    let error = outcome.expect_err("cargo cannot read a broken manifest");
    assert!(matches!(error, ErrorCargoMetadata::CargoFailure { .. }));
    assert!(error.to_string().starts_with("cargo metadata falló con"));
    let manifest = format!("{name}/Cargo.toml");
    assert!(error.to_string().contains(&manifest), "{error}");
}

#[test]
fn repository_arrows_follow_layer_boundaries() {
    let violations = check_layers(graph_of_repository());
    assert!(
        violations.is_empty(),
        "fallas de capas:\n{}",
        format_output(&violations)
    );
}

#[test]
fn repository_has_no_forbidden_dependencies() {
    let violations = check_forbidden(graph_of_repository());
    assert!(
        violations.is_empty(),
        "fallas de dependencias prohibidas:\n{}",
        format_output(&violations)
    );
}

/// source files of each own crate, read only once.
fn sources_of_repository() -> &'static [(String, Vec<FileSource>)] {
    static SOURCES: OnceLock<Vec<(String, Vec<FileSource>)>> = OnceLock::new();
    SOURCES.get_or_init(|| {
        let object_graph = graph_of_repository();
        let root = root_of_workspace();
        object_graph
            .names_own()
            .map(|object_name| {
                let node = object_graph
                    .node(object_name)
                    .unwrap_or_else(|| panic!("{object_name} debe ser un crate del grafo"));
                let files = read_sources(&root, node).unwrap_or_else(|error| panic!("{error}"));
                (object_name.to_owned(), files)
            })
            .collect()
    })
}

#[test]
fn reads_roots_of_all_crates() {
    // if nothing were read, the text nets would be looking at nothing
    for (object_name, files) in sources_of_repository() {
        assert!(
            files.iter().any(|file_item| file_item.is_root),
            "no se encontró la raíz de {object_name}"
        );
    }
}

#[test]
fn no_crate_names_an_unowned_crate_in_its_source() {
    let owned_items: Vec<&str> = graph_of_repository().names_own().collect();
    let violations: Vec<_> = sources_of_repository()
        .iter()
        .flat_map(|(object_name, files)| check_mentions(object_name, &owned_items, files))
        .collect();
    assert!(
        violations.is_empty(),
        "fallas de nombres de crates en el código:\n{}",
        format_output(&violations)
    );
}

#[test]
fn unsafe_is_limited_to_concurrency_and_ffi_roots() {
    let violations: Vec<_> = sources_of_repository()
        .iter()
        .flat_map(|(object_name, files)| check_unsafe(object_name, files))
        .collect();
    assert!(
        violations.is_empty(),
        "fallas de la política de unsafe:\n{}",
        format_output(&violations)
    );
}

#[test]
fn complete_repository_codebase_has_no_failures() {
    let owned_items: Vec<&str> = graph_of_repository().names_own().collect();
    let violations: Vec<_> = sources_of_repository()
        .iter()
        .flat_map(|(object_name, files)| verify_code(object_name, &owned_items, files))
        .collect();
    assert!(
        violations.is_empty(),
        "fallas en el código:\n{}",
        format_output(&violations)
    );
}

#[test]
fn full_repository_graph_has_no_failures() {
    let violations = verify_graph(graph_of_repository());
    assert!(
        violations.is_empty(),
        "fallas del grafo de dependencias:\n{}",
        format_output(&violations)
    );
}
