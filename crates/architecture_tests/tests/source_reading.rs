//! tests of reading source files, with folders set up in cargo's temporary directory.

use std::fs;
use std::path::Path;
use std::process::Command;

use architecture_tests::model::NodeCrate;
use architecture_tests::source_items::read_sources;

/// A new folder for each test, which goes away with it. Another run at the same time has its own.
fn folder_of_test(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(name)
        .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
        .unwrap_or_else(|error| panic!("no folder for {name}: {error}"))
}

fn author(file_path: &Path, contents_value: &str) {
    let Some(folder) = file_path.parent() else {
        panic!("{} no tiene carpeta", file_path.display());
    };
    fs::create_dir_all(folder)
        .unwrap_or_else(|error| panic!("no se pudo crear {}: {error}", folder.display()));
    fs::write(file_path, contents_value)
        .unwrap_or_else(|error| panic!("no se pudo escribir {}: {error}", file_path.display()));
}

#[test]
fn reads_src_tests_benches_examples_and_build_rs_in_sorted_relative_path_order() {
    let folder = folder_of_test("fuentes_lee");
    let base = folder.path();
    let crate_a = base.join("crates/a");
    author(&crate_a.join("src/lib.rs"), "pub fn f() {}");
    author(&crate_a.join("src/interno/mod.rs"), "// interno");
    author(&crate_a.join("src/notas.txt"), "no es rust");
    author(&crate_a.join("tests/uno.rs"), "#[test] fn t() {}");
    author(&crate_a.join("benches/medida.rs"), "// banco");
    author(&crate_a.join("examples/uso.rs"), "fn main() {}");
    author(&crate_a.join("build.rs"), "fn main() {}");
    author(&crate_a.join("otro/fuera.rs"), "// no se lee");
    let node = NodeCrate {
        own: true,
        directory: Some(crate_a.clone()),
        roots: vec![crate_a.join("src/lib.rs")],
        ..NodeCrate::default()
    };

    let files = read_sources(base, &node).expect("se puede leer");

    let routes: Vec<_> = files.iter().map(|a| a.file_path.as_str()).collect();
    assert_eq!(
        routes,
        [
            "crates/a/benches/medida.rs",
            "crates/a/build.rs",
            "crates/a/examples/uso.rs",
            "crates/a/src/interno/mod.rs",
            "crates/a/src/lib.rs",
            "crates/a/tests/uno.rs"
        ]
    );
    let roots: Vec<_> = files.iter().map(|a| a.is_root).collect();
    assert_eq!(roots, [false, false, false, false, true, false]);
    assert_eq!(files[4].contents_value, "pub fn f() {}");
}

// A module that hangs outside the usual folders is read, with the ones that it declares in turn.
#[test]
fn a_module_with_a_path_of_its_own_is_read() {
    let folder = folder_of_test("fuentes_path");
    let base = folder.path();
    let crate_c = base.join("crates/c");
    let root = crate_c.join("src/lib.rs");
    author(&root, "#[path = \"../shared/helper.rs\"]\nmod helper;\n");
    let helper = "#[path = \"../deep/other.rs\"] mod other; // path = \"none.rs\"";
    author(&crate_c.join("shared/helper.rs"), helper);
    // what the comment names is there, and it is still no module
    author(&crate_c.join("shared/none.rs"), "unsafe {}");
    author(&crate_c.join("deep/other.rs"), "use forbidden::Thing;");
    let node = NodeCrate {
        own: true,
        directory: Some(crate_c),
        roots: vec![root],
        ..NodeCrate::default()
    };
    let files = read_sources(base, &node).expect("se puede leer");
    let read = |name: &str| {
        files
            .iter()
            .filter(|file| file.file_path.ends_with(name))
            .count()
    };
    assert_eq!(files.len(), 3);
    assert_eq!(
        ["lib.rs", "shared/helper.rs", "deep/other.rs"].map(read),
        [1; 3]
    );
}

// The modules of a file with a path of its own are beside it, and they need no path.
#[test]
fn the_plain_modules_of_a_module_with_a_path_are_read() {
    let folder = folder_of_test("fuentes_path_comun");
    let base = folder.path();
    let crate_d = base.join("crates/d");
    let root = crate_d.join("src/lib.rs");
    author(&root, "#[path = \"../shared/mod.rs\"]\nmod helper;\n");
    author(
        &crate_d.join("shared/mod.rs"),
        "mod other;\nmod deep { mod last; }",
    );
    author(&crate_d.join("shared/other.rs"), "use forbidden::Thing;");
    author(&crate_d.join("shared/deep/last.rs"), "");
    author(&crate_d.join("shared/stranger.rs"), "");
    let node = NodeCrate {
        own: true,
        directory: Some(crate_d),
        roots: vec![root],
        ..NodeCrate::default()
    };
    let files = read_sources(base, &node).expect("se puede leer");
    let read: Vec<_> = files.iter().map(|file| file.file_path.as_str()).collect();
    assert_eq!(
        read,
        [
            "crates/d/shared/deep/last.rs",
            "crates/d/shared/mod.rs",
            "crates/d/shared/other.rs",
            "crates/d/src/lib.rs"
        ]
    );
}

#[test]
fn crate_without_tests_or_known_directory_is_not_an_error() {
    let folder = folder_of_test("fuentes_sin_tests");
    let base = folder.path();
    let crate_b = base.join("crates/b");
    author(&crate_b.join("src/lib.rs"), "");
    let node = NodeCrate {
        own: true,
        directory: Some(crate_b),
        ..NodeCrate::default()
    };
    assert_eq!(read_sources(base, &node).expect("se puede leer").len(), 1);
    let without_folder = read_sources(base, &NodeCrate::default()).expect("se puede leer");
    assert_eq!(without_folder, []);
}

#[test]
fn unreadable_file_error_includes_path() {
    let folder = folder_of_test("fuentes_ilegible");
    let base = folder.path();
    let crate_c = base.join("crates/c");
    // bytes that are not UTF-8
    fs::create_dir_all(crate_c.join("src")).expect("se puede crear");
    fs::write(crate_c.join("src/lib.rs"), [0xff_u8, 0xfe, 0xfd]).expect("se puede escribir");
    let node = NodeCrate {
        own: true,
        directory: Some(crate_c),
        ..NodeCrate::default()
    };
    let error = read_sources(base, &node).expect_err("no es utf-8");
    assert!(error.to_string().starts_with("no se pudo leer "));
    assert!(error.to_string().contains("lib.rs"));
}

#[test]
fn missing_build_rs_file_or_named_directory_is_not_read() {
    let folder = folder_of_test("fuentes_sin_build");
    let base = folder.path();
    let crate_d = base.join("crates/d");
    author(&crate_d.join("src/lib.rs"), "");
    // a folder with that name is not a build script
    author(&crate_d.join("build.rs/dentro.txt"), "no es rust");
    let node = NodeCrate {
        own: true,
        directory: Some(crate_d),
        ..NodeCrate::default()
    };
    let routes: Vec<_> = read_sources(base, &node)
        .unwrap_or_else(|error| panic!("{error}"))
        .into_iter()
        .map(|file_item| file_item.file_path)
        .collect();
    assert_eq!(routes, ["crates/d/src/lib.rs"]);
}

#[test]
fn reads_declared_targets_outside_standard_directories() {
    let folder = folder_of_test("fuentes_objetivos_personalizados");
    let base = folder.path();
    let directory = base.join("crates/a");
    author(&directory.join("src/lib.rs"), "#![forbid(unsafe_code)]");
    author(&directory.join("otro/main.rs"), "fn main() {}");
    author(&directory.join("otro/modulo.rs"), "// módulo del binario");
    author(&directory.join("compilacion/inicio.rs"), "fn main() {}");
    let node = NodeCrate {
        own: true,
        directory: Some(directory.clone()),
        roots: vec![directory.join("src/lib.rs"), directory.join("otro/main.rs")],
        sources_additional: vec![directory.join("compilacion/inicio.rs")],
        ..NodeCrate::default()
    };
    let files = read_sources(base, &node).expect("se puede leer");
    assert!(
        files
            .iter()
            .any(|a| a.file_path == "crates/a/otro/main.rs" && a.is_root)
    );
    assert!(
        files
            .iter()
            .any(|a| a.file_path == "crates/a/otro/modulo.rs")
    );
    assert!(
        files
            .iter()
            .any(|a| a.file_path == "crates/a/compilacion/inicio.rs" && !a.is_root)
    );
}

/// a crate with an optional dependency, two features that exclude each other and its own targets.
fn write_two_crates(base: &Path) {
    author(
        &base.join("Cargo.toml"),
        "[workspace]\nresolver = '2'\nmembers = ['domain', 'messages']\n",
    );
    author(
        &base.join("domain/Cargo.toml"),
        "[package]\nname = 'domain'\nversion = '0.1.0'\nedition = '2021'\nbuild = 'compilacion/inicio.rs'\n[dependencies]\nmessages = { path = '../messages', optional = true }\n[features]\nuno = []\ndos = []\n[[bin]]\nname = 'extra'\npath = 'otro/main.rs'\n",
    );
    author(
        &base.join("domain/src/lib.rs"),
        "#[cfg(all(feature = \"uno\", feature = \"dos\"))] compile_error!(\"incompatibles\");",
    );
    author(&base.join("domain/otro/main.rs"), "fn main() {}");
    author(&base.join("domain/compilacion/inicio.rs"), "fn main() {}");
    author(
        &base.join("messages/Cargo.toml"),
        "[package]\nname = 'messages'\nversion = '0.1.0'\nedition = '2021'\n",
    );
    author(&base.join("messages/src/lib.rs"), "");
}

#[test]
fn cargo_reports_optional_dependencies_and_custom_targets() {
    use architecture_tests::model::TypeDependency;
    use architecture_tests::reading::read_graph;

    let folder = folder_of_test("metadata_opcionales_y_objetivos");
    let base = folder.path();
    write_two_crates(base);
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    assert!(
        Command::new(&cargo)
            .args(["generate-lockfile", "--offline"])
            .current_dir(base)
            .status()
            .expect("cargo disponible")
            .success()
    );
    let object_graph = read_graph(&cargo, base)
        .expect("cargo metadata acepta funciones incompatibles sin compilar");
    assert!(
        object_graph
            .requirements("domain")
            .any(|d| d.destination == "messages" && d.value_type == TypeDependency::Normal)
    );
    let node = object_graph.node("domain").expect("domain existe");
    let source_items = read_sources(base, node).expect("fuentes legibles");
    assert!(
        source_items
            .iter()
            .any(|a| a.file_path == "domain/otro/main.rs" && a.is_root)
    );
    assert!(
        source_items
            .iter()
            .any(|a| a.file_path == "domain/compilacion/inicio.rs" && !a.is_root)
    );
}

// Cargo compiles the file that a link names, and these tests would not read it.
#[cfg(unix)]
#[test]
fn a_linked_module_is_an_error() {
    let folder = folder_of_test("fuentes_enlace");
    let base = folder.path();
    let crate_a = base.join("crates/a");
    author(&crate_a.join("src/lib.rs"), "pub fn f() {}");
    author(&base.join("apart.rs"), "unsafe fn hidden() {}");
    author(&crate_a.join("tests/case.rs"), "mod aux;");
    fs::create_dir_all(crate_a.join("tests/case")).unwrap_or_else(|error| panic!("{error}"));
    std::os::unix::fs::symlink(base.join("apart.rs"), crate_a.join("tests/case/aux.rs"))
        .unwrap_or_else(|error| panic!("{error}"));
    let node = NodeCrate {
        directory: Some(crate_a),
        ..NodeCrate::default()
    };
    let error = read_sources(base, &node).err();
    assert!(error.is_some_and(|error| error.file_path.ends_with("aux.rs")));
}

#[test]
fn modules_of_a_target_next_to_the_manifest_are_read() {
    let folder = folder_of_test("fuentes_modulos_junto_al_manifiesto");
    let base = folder.path();
    let directory = base.join("crates/e");
    author(&directory.join("src/lib.rs"), "");
    author(&directory.join("build.rs"), "mod auxiliar;\nfn main() {}");
    author(&directory.join("auxiliar.rs"), "unsafe fn f() {}");
    author(&directory.join("auxiliar/interno.rs"), "");
    author(&directory.join("target/generado.rs"), "");
    let node = NodeCrate {
        own: true,
        directory: Some(directory),
        ..NodeCrate::default()
    };
    let files = read_sources(base, &node).unwrap_or_else(|error| panic!("{error}"));
    let routes: Vec<_> = files.iter().map(|file| file.file_path.as_str()).collect();
    assert_eq!(
        routes,
        [
            "crates/e/auxiliar/interno.rs",
            "crates/e/auxiliar.rs",
            "crates/e/build.rs",
            "crates/e/src/lib.rs",
        ]
    );
    let violations = architecture_tests::policy_unsafe::check_unsafe("domain", &files);
    assert_ne!(violations, []);
}

// The modules of an inline module are in a folder with its name, and nothing else has that name.
#[test]
fn modules_of_an_inline_module_next_to_the_manifest_are_read() {
    let folder = folder_of_test("fuentes_modulos_en_linea");
    let base = folder.path();
    let directory = base.join("crates/e");
    author(
        &directory.join("build.rs"),
        "mod auxiliar { mod interno; }\nfn main() {}",
    );
    author(&directory.join("auxiliar/interno.rs"), "unsafe fn f() {}");
    author(&directory.join("target/generado.rs"), "unsafe fn g() {}");
    let node = NodeCrate {
        own: true,
        directory: Some(directory),
        ..NodeCrate::default()
    };
    let files = read_sources(base, &node).unwrap_or_else(|error| panic!("{error}"));
    let routes: Vec<_> = files.iter().map(|file| file.file_path.as_str()).collect();
    assert_eq!(
        routes,
        ["crates/e/auxiliar/interno.rs", "crates/e/build.rs"]
    );
    let violations = architecture_tests::policy_unsafe::check_unsafe("domain", &files);
    assert!(
        violations
            .iter()
            .any(|violation| violation.to_string().contains("auxiliar/interno.rs:1"))
    );
}

// Two runs of the same test do not touch the files of each other.
#[test]
fn each_run_has_its_own_folder() {
    let [first, second] = [(); 2].map(|()| folder_of_test("fuentes_propias"));
    author(&first.path().join("kept.rs"), "// kept");
    assert_ne!(first.path(), second.path());
    drop(second);
    assert!(first.path().join("kept.rs").exists());
}
