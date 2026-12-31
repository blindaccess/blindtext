//! reading and decoding the output of `cargo metadata --format-version 1`.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::model::{GraphCrates, NodeCrate, TypeDependency};

/// everything that can go wrong when obtaining or decoding `cargo metadata`.
#[derive(Debug)]
pub enum ErrorCargoMetadata {
    NoCouldExecute {
        cargo: String,
        cause: String,
    },
    CargoFailure {
        current_status: String,
        output_error: String,
    },
    OutputNoUtf8,
    JsonInvalid(String),
    FieldInvalid(String),
    Unresolved,
    PackageUnknown(String),
}

impl fmt::Display for ErrorCargoMetadata {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoCouldExecute { cargo, cause } => {
                write!(f, "no se pudo ejecutar {cargo} metadata: {cause}")
            }
            Self::CargoFailure {
                current_status,
                output_error,
            } => write!(
                f,
                "cargo metadata falló con {current_status}: {}",
                output_error.trim()
            ),
            Self::OutputNoUtf8 => write!(f, "la salida de cargo metadata no es utf-8 válido"),
            Self::JsonInvalid(cause) => {
                write!(f, "la salida de cargo metadata no es json válido: {cause}")
            }
            Self::FieldInvalid(data_field) => write!(
                f,
                "la salida de cargo metadata no tiene el campo `{data_field}` o tiene un tipo inesperado"
            ),
            Self::Unresolved => write!(
                f,
                "la salida de cargo metadata no trae `resolve`: no se puede leer el grafo de dependencias"
            ),
            Self::PackageUnknown(id) => write!(
                f,
                "cargo metadata nombra el paquete `{id}` en `resolve` pero no está en `packages`"
            ),
        }
    }
}

impl std::error::Error for ErrorCargoMetadata {}

/// runs `cargo metadata --format-version 1 --locked --all-features` from `root` and returns its
/// output.
///
/// # Errors
///
/// if the binary cannot be launched, if cargo ends with an error, or if the output is not UTF-8.
pub fn execute_cargo_metadata(cargo: &OsStr, root: &Path) -> Result<String, ErrorCargoMetadata> {
    let output_result = Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--locked",
            "--all-features",
        ])
        .current_dir(root)
        .output()
        .map_err(|cause| ErrorCargoMetadata::NoCouldExecute {
            cargo: cargo.to_string_lossy().into_owned(),
            cause: cause.to_string(),
        })?;
    if !output_result.status.success() {
        return Err(ErrorCargoMetadata::CargoFailure {
            current_status: output_result.status.to_string(),
            output_error: String::from_utf8_lossy(&output_result.stderr).into_owned(),
        });
    }
    String::from_utf8(output_result.stdout).map_err(|_| ErrorCargoMetadata::OutputNoUtf8)
}

/// runs cargo and decodes the graph.
///
/// # Errors
///
/// those of [`execute_cargo_metadata`] and [`decode_metadata`].
pub fn read_graph(cargo: &OsStr, root: &Path) -> Result<GraphCrates, ErrorCargoMetadata> {
    decode_metadata(&execute_cargo_metadata(cargo, root)?)
}

fn field_invalid(file_path: &str) -> ErrorCargoMetadata {
    ErrorCargoMetadata::FieldInvalid(file_path.to_owned())
}

fn spoken_text<'a>(
    input_value: &'a Value,
    data_field: &str,
    file_path: &str,
) -> Result<&'a str, ErrorCargoMetadata> {
    input_value
        .get(data_field)
        .and_then(Value::as_str)
        .ok_or_else(|| field_invalid(&format!("{file_path}{data_field}")))
}

fn listing<'a>(
    input_value: &'a Value,
    data_field: &str,
    file_path: &str,
) -> Result<&'a [Value], ErrorCargoMetadata> {
    input_value
        .get(data_field)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| field_invalid(&format!("{file_path}{data_field}")))
}

/// package kinds that count as roots of own code: libraries and binaries.
fn is_goal_of_code(goal: &Value) -> bool {
    const FOREIGN: [&str; 4] = ["test", "bench", "example", "custom-build"];
    goal.get("kind")
        .and_then(Value::as_array)
        .is_some_and(|types| {
            !types.is_empty()
                && types
                    .iter()
                    .filter_map(Value::as_str)
                    .all(|value_type| !FOREIGN.contains(&value_type))
        })
}

fn type_of_dependency(
    class_kind: &Value,
    file_path: &str,
) -> Result<TypeDependency, ErrorCargoMetadata> {
    match class_kind.get("kind") {
        Some(Value::Null) => Ok(TypeDependency::Normal),
        Some(Value::String(value_type)) if value_type == "dev" => Ok(TypeDependency::Development),
        Some(Value::String(value_type)) if value_type == "build" => Ok(TypeDependency::Compilation),
        _ => Err(field_invalid(&format!("{file_path}kind"))),
    }
}

/// decodes the JSON of `cargo metadata`: own crates according to `workspace_members` and arrows
/// with their kind according to `resolve`, transitive ones included.
///
/// # Errors
///
/// if the text is not JSON, an expected field is missing, or `resolve` is null.
pub fn decode_metadata(text_json: &str) -> Result<GraphCrates, ErrorCargoMetadata> {
    let root: Value = serde_json::from_str(text_json)
        .map_err(|cause| ErrorCargoMetadata::JsonInvalid(cause.to_string()))?;
    let participants: BTreeSet<&str> = listing(&root, "workspace_members", "")?
        .iter()
        .map(|member| {
            member
                .as_str()
                .ok_or_else(|| field_invalid("workspace_members[]"))
        })
        .collect::<Result<_, _>>()?;
    let mut object_graph = GraphCrates::new();
    let names_per_id = read_packages(&root, &participants, &mut object_graph)?;
    read_resolved(&root, &names_per_id, &mut object_graph)?;
    read_declared(&root, &participants, &mut object_graph)?;
    Ok(object_graph)
}

/// adds the crates, and returns the name of each package id.
fn read_packages<'a>(
    root: &'a Value,
    participants: &BTreeSet<&str>,
    object_graph: &mut GraphCrates,
) -> Result<BTreeMap<&'a str, &'a str>, ErrorCargoMetadata> {
    let mut names_per_id = BTreeMap::new();
    for (item_index, bundle) in listing(root, "packages", "")?.iter().enumerate() {
        let file_path = format!("packages[{item_index}].");
        let id = spoken_text(bundle, "id", &file_path)?;
        let object_name = spoken_text(bundle, "name", &file_path)?;
        names_per_id.insert(id, object_name);
        let own = participants.contains(id);
        let node = object_graph.add_crate(object_name, own);
        if own {
            read_targets(bundle, &file_path, node)?;
        }
    }
    Ok(names_per_id)
}

/// notes the folder of an own crate and the root file of each of its targets.
fn read_targets(
    bundle: &Value,
    file_path: &str,
    node: &mut NodeCrate,
) -> Result<(), ErrorCargoMetadata> {
    let manifest = PathBuf::from(spoken_text(bundle, "manifest_path", file_path)?);
    node.directory = manifest.parent().map(Path::to_path_buf);
    for goal in listing(bundle, "targets", file_path)? {
        let source = PathBuf::from(spoken_text(goal, "src_path", file_path)?);
        if is_goal_of_code(goal) {
            node.roots.push(source);
        } else {
            node.sources_additional.push(source);
        }
    }
    Ok(())
}

/// adds the arrows that cargo resolved, transitive ones included.
fn read_resolved(
    root: &Value,
    names_per_id: &BTreeMap<&str, &str>,
    object_graph: &mut GraphCrates,
) -> Result<(), ErrorCargoMetadata> {
    let resolve = root
        .get("resolve")
        .filter(|resolve| !resolve.is_null())
        .ok_or(ErrorCargoMetadata::Unresolved)?;
    for (item_index, node) in listing(resolve, "nodes", "resolve.")?.iter().enumerate() {
        let file_path = format!("resolve.nodes[{item_index}].");
        let origin_state = name_of(names_per_id, node, "id", &file_path)?;
        for dependency in listing(node, "deps", &file_path)? {
            let path_types = format!("{file_path}deps[].");
            let destination = name_of(names_per_id, dependency, "pkg", &path_types)?;
            for value_type in kinds_of(dependency, &path_types)? {
                object_graph.add_dependency(origin_state, destination, value_type);
            }
        }
    }
    Ok(())
}

/// the name of the package whose id is in a field.
fn name_of<'a>(
    names_per_id: &BTreeMap<&str, &'a str>,
    input_value: &Value,
    data_field: &str,
    file_path: &str,
) -> Result<&'a str, ErrorCargoMetadata> {
    let id = spoken_text(input_value, data_field, file_path)?;
    names_per_id
        .get(id)
        .copied()
        .ok_or_else(|| ErrorCargoMetadata::PackageUnknown(id.to_owned()))
}

/// the kinds of a resolved dependency, which has at least one.
fn kinds_of(
    dependency: &Value,
    file_path: &str,
) -> Result<Vec<TypeDependency>, ErrorCargoMetadata> {
    let classes = listing(dependency, "dep_kinds", file_path)?;
    if classes.is_empty() {
        return Err(field_invalid(&format!("{file_path}dep_kinds")));
    }
    let file_path = format!("{file_path}dep_kinds[].");
    classes
        .iter()
        .map(|class_kind| type_of_dependency(class_kind, &file_path))
        .collect()
}

/// adds the arrows of the own manifests. they also declare optional dependencies not present in
/// resolve: taking them avoids losing an arrow even if it is not enabled.
fn read_declared(
    root: &Value,
    participants: &BTreeSet<&str>,
    object_graph: &mut GraphCrates,
) -> Result<(), ErrorCargoMetadata> {
    for (item_index, bundle) in listing(root, "packages", "")?.iter().enumerate() {
        let file_path = format!("packages[{item_index}].");
        let is_own = participants.contains(spoken_text(bundle, "id", &file_path)?);
        if !is_own || bundle.get("dependencies").is_none() {
            continue;
        }
        read_manifest(bundle, &file_path, object_graph)?;
    }
    Ok(())
}

/// adds the arrows that one manifest declares.
fn read_manifest(
    bundle: &Value,
    file_path: &str,
    object_graph: &mut GraphCrates,
) -> Result<(), ErrorCargoMetadata> {
    let origin_state = spoken_text(bundle, "name", file_path)?;
    let path_types = format!("{file_path}dependencies[].");
    for dependency in listing(bundle, "dependencies", file_path)? {
        let destination = spoken_text(dependency, "name", &path_types)?;
        let value_type = type_of_dependency(dependency, &path_types)?;
        object_graph.add_dependency(origin_state, destination, value_type);
    }
    Ok(())
}

#[cfg(test)]
mod test_suite {
    use super::*;

    /// minimal cargo output: two own crates, one external, and one of each arrow kind.
    const EXAMPLE: &str = r#"{
      "packages": [
        {"id": "path+file:///r/crates/domain#domain@1.0.0", "name": "domain",
         "manifest_path": "/r/crates/domain/Cargo.toml",
         "targets": [
           {"kind": ["lib"], "name": "domain", "src_path": "/r/crates/domain/src/lib.rs"},
           {"kind": ["test"], "name": "t", "src_path": "/r/crates/domain/tests/t.rs"}]},
        {"id": "path+file:///r/crates/application_layer#application_layer@1.0.0", "name": "application_layer",
         "manifest_path": "/r/crates/application_layer/Cargo.toml",
         "targets": [{"kind": ["bin"], "name": "a", "src_path": "/r/crates/application_layer/src/main.rs"},
                     {"kind": ["custom-build"], "name": "build-script-build", "src_path": "/r/crates/application_layer/build.rs"}]},
        {"id": "registry+https://x#serde@1.0.0", "name": "serde",
         "manifest_path": "/c/serde/Cargo.toml", "targets": []}
      ],
      "workspace_members": [
        "path+file:///r/crates/domain#domain@1.0.0",
        "path+file:///r/crates/application_layer#application_layer@1.0.0"],
      "resolve": {"nodes": [
        {"id": "path+file:///r/crates/domain#domain@1.0.0", "deps": []},
        {"id": "path+file:///r/crates/application_layer#application_layer@1.0.0", "deps": [
          {"name": "domain", "pkg": "path+file:///r/crates/domain#domain@1.0.0",
           "dep_kinds": [{"kind": null, "target": null}, {"kind": "dev", "target": null}]},
          {"name": "serde", "pkg": "registry+https://x#serde@1.0.0",
           "dep_kinds": [{"kind": "build", "target": null}]}]},
        {"id": "registry+https://x#serde@1.0.0", "deps": []}
      ]}
    }"#;

    #[test]
    fn distinguishes_owned_from_external_workspace_members() {
        let object_graph = decode_metadata(EXAMPLE).expect("el ejemplo es válido");
        assert_eq!(
            object_graph.names_own().collect::<Vec<_>>(),
            ["application_layer", "domain"]
        );
        assert!(!object_graph.is_own("serde"));
    }

    #[test]
    fn loads_dependencies_with_their_types() {
        let object_graph = decode_metadata(EXAMPLE).expect("el ejemplo es válido");
        let arrows: Vec<_> = object_graph
            .requirements("application_layer")
            .map(|d| (d.destination.as_str(), d.value_type))
            .collect();
        assert_eq!(
            arrows,
            [
                ("domain", TypeDependency::Normal),
                ("domain", TypeDependency::Development),
                ("serde", TypeDependency::Compilation),
            ]
        );
    }

    #[test]
    fn saves_owned_crate_directories_and_roots() {
        let object_graph = decode_metadata(EXAMPLE).expect("el ejemplo es válido");
        let domain = object_graph.node("domain").expect("existe");
        assert_eq!(domain.directory, Some(PathBuf::from("/r/crates/domain")));
        assert_eq!(domain.roots, [PathBuf::from("/r/crates/domain/src/lib.rs")]);
        let application_layer = object_graph.node("application_layer").expect("existe");
        assert_eq!(
            application_layer.roots,
            [PathBuf::from("/r/crates/application_layer/src/main.rs")]
        );
        assert!(
            object_graph
                .node("serde")
                .expect("existe")
                .directory
                .is_none()
        );
    }

    #[test]
    fn declared_optional_dependencies_are_checked_even_when_unresolved() {
        let mut metadata: Value = serde_json::from_str(EXAMPLE).expect("json válido");
        metadata["packages"][0]["dependencies"] = serde_json::json!([
            {"name": "tokio", "kind": null, "optional": true},
            {"name": "messages", "kind": "build", "optional": true}
        ]);
        let object_graph = decode_metadata(&metadata.to_string()).expect("metadata válida");
        assert!(
            object_graph
                .requirements("domain")
                .any(|d| d.destination == "tokio" && d.value_type == TypeDependency::Normal)
        );
        assert!(object_graph.requirements("domain").any(
            |d| d.destination == "messages" && d.value_type == TypeDependency::Compilation
        ));
    }

    #[test]
    fn malformed_json_returns_clear_error() {
        let error = decode_metadata("{ no es json").expect_err("debe fallar");
        assert!(matches!(error, ErrorCargoMetadata::JsonInvalid(_)));
        assert!(
            error
                .to_string()
                .starts_with("la salida de cargo metadata no es json válido")
        );
    }

    #[test]
    fn null_resolve_returns_clear_error() {
        let json = r#"{"packages": [], "workspace_members": [], "resolve": null}"#;
        let error = decode_metadata(json).expect_err("debe fallar");
        assert!(matches!(error, ErrorCargoMetadata::Unresolved));
        assert!(error.to_string().contains("no trae `resolve`"));
    }

    #[test]
    fn missing_fields_error_names_the_field() {
        let without_members = r#"{"packages": [], "resolve": {"nodes": []}}"#;
        let error = decode_metadata(without_members).expect_err("debe fallar");
        assert_eq!(
            error.to_string(),
            "la salida de cargo metadata no tiene el campo `workspace_members` o tiene un tipo inesperado"
        );
        let without_name =
            r#"{"packages": [{"id": "x"}], "workspace_members": [], "resolve": {"nodes": []}}"#;
        let error = decode_metadata(without_name).expect_err("debe fallar");
        assert!(error.to_string().contains("`packages[0].name`"));
    }

    #[test]
    fn unknown_package_in_resolve_returns_error() {
        let json = r#"{"packages": [], "workspace_members": [],
            "resolve": {"nodes": [{"id": "fantasma", "deps": []}]}}"#;
        let error = decode_metadata(json).expect_err("debe fallar");
        assert!(matches!(error, ErrorCargoMetadata::PackageUnknown(_)));
        assert!(error.to_string().contains("`fantasma`"));
    }

    #[test]
    fn unknown_or_empty_dependency_type_returns_error() {
        let base = |classes: &str| {
            format!(
                r#"{{"packages": [{{"id": "a", "name": "a", "manifest_path": "/a/Cargo.toml", "targets": []}}],
                "workspace_members": ["a"],
                "resolve": {{"nodes": [{{"id": "a", "deps": [{{"name": "a", "pkg": "a", "dep_kinds": {classes}}}]}}]}}}}"#
            )
        };
        let rare = decode_metadata(&base(r#"[{"kind": "raro"}]"#)).expect_err("debe fallar");
        assert!(rare.to_string().contains("kind"));
        let blank = decode_metadata(&base("[]")).expect_err("debe fallar");
        assert!(blank.to_string().contains("dep_kinds"));
        assert!(decode_metadata(&base(r#"[{"kind": null}]"#)).is_ok());
    }

    #[test]
    fn missing_cargo_binary_returns_clear_error() {
        let error =
            execute_cargo_metadata(OsStr::new("/no/existe/cargo_falso"), &std::env::temp_dir())
                .expect_err("debe fallar");
        assert!(matches!(error, ErrorCargoMetadata::NoCouldExecute { .. }));
        assert!(
            error
                .to_string()
                .starts_with("no se pudo ejecutar /no/existe/cargo_falso metadata")
        );
    }
}
