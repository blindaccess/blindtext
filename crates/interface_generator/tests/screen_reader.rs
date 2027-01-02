//! Tests of the reader against the real XML files in `interfaces/`.

#![allow(clippy::unwrap_used)]
use interface_generator::error::ErrorReader;
use interface_generator::folder::read_plain;
use interface_generator::model::{Direction, Interface};
use interface_generator::screen_reader::read_interfaces;
use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../interfaces")
}

fn read_folder(folder: &Path) -> Vec<Interface> {
    let mut all_items = Vec::new();
    for input_entry in fs::read_dir(folder).unwrap() {
        let file_path = input_entry.unwrap().path();
        if file_path.extension().is_some_and(|e| e == "xml") {
            let xml = read_plain(&file_path).unwrap();
            let read_items =
                read_interfaces(&xml).unwrap_or_else(|e| panic!("{}: {e}", file_path.display()));
            all_items.extend(read_items);
        }
    }
    all_items
}

#[test]
fn atspi_has_249_members() {
    let interfaces = read_folder(&root().join("atspi"));
    let total: usize = interfaces.iter().map(Interface::amount_members).sum();
    assert_eq!(total, 249);
}

#[test]
fn get_string_at_offset_has_ii_signature() {
    let interfaces = read_folder(&root().join("atspi"));
    let text_interface = interfaces
        .iter()
        .find(|i| i.object_name == "org.a11y.atspi.Text")
        .unwrap();
    let method = text_interface
        .methods
        .iter()
        .find(|m| m.object_name == "GetStringAtOffset")
        .unwrap();
    let entries: String = method
        .call_arguments
        .iter()
        .filter(|a| a.direction_value == Direction::Input)
        .map(|a| a.signature.as_str())
        .collect();
    assert_eq!(entries, "iu");
    assert_eq!(method.call_arguments.len(), 5);
}

#[test]
fn other_xml_files_parse_without_failure() {
    for folder in ["portales", "sistema", "voz", "wayland"] {
        assert!(!read_folder(&root().join(folder)).is_empty(), "{folder}");
    }
}

// A file that was cut at its beginning would take its interface out of the generated code.
#[test]
fn rejects_a_document_without_its_element() {
    for empty in ["", "  \n", "<?xml version=\"1.0\"?>", "<!-- nothing -->"] {
        assert_eq!(read_interfaces(empty), Err(ErrorReader::WithoutRoot));
    }
    for text in ["words", "words <node/>", "<node/> words"] {
        assert_eq!(read_interfaces(text), Err(ErrorReader::TextOutside));
    }
    assert!(read_interfaces("<node/><node/>").is_err());
    assert_eq!(read_interfaces("<node/>\n"), Ok(Vec::new()));
}

#[test]
fn rejects_crossed_closers_and_unclosed_label() {
    assert_eq!(
        read_interfaces("<node><interface name=\"a\"></node>"),
        Err(ErrorReader::ShutdownUnexpected("node".into()))
    );
    assert_eq!(
        read_interfaces("<node>"),
        Err(ErrorReader::WithoutClose("node".into()))
    );
}

#[test]
fn rejects_unnamed_member() {
    let xml = "<node><interface name=\"a\"><method/></interface></node>";
    assert!(matches!(
        read_interfaces(xml),
        Err(ErrorReader::MissingAttribute { .. })
    ));
}

// What is out of its place would be added to the member before.
#[test]
fn a_member_out_of_its_interface_is_refused() {
    for (xml, name) in [
        (
            "<node><interface name=\"a\"><method name=\"A\"/></interface>\
             <method name=\"B\"><arg type=\"u\"/></method></node>",
            "method",
        ),
        (
            "<node><interface name=\"a\"><method name=\"A\"/><arg type=\"u\"/></interface></node>",
            "arg",
        ),
        // the method after it would be taken for one of the interface inside
        (
            "<node><interface name=\"a\"><interface name=\"b\"/><method name=\"A\"/></interface></node>",
            "interface",
        ),
    ] {
        let expected = ErrorReader::ElementOutsideOfPlace(name.into());
        assert_eq!(read_interfaces(xml), Err(expected));
    }
}

// A pipe that nobody writes is an error at once, also when it arrives after the listing.
#[cfg(unix)]
#[test]
fn a_pipe_is_not_an_interface() {
    use interface_generator::folder::{list_xml, read_files, read_folder};

    let name = format!("interface_pipe-{}", std::process::id());
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::create_dir(&folder).unwrap();
    let pipe = folder.join("pipe.xml");
    fs::write(&pipe, "<node/>").unwrap();
    let listed = list_xml(&folder).unwrap();
    fs::remove_file(&pipe).unwrap();
    let status = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(status.unwrap().success());
    // a read that waits for the pipe fails the test instead of holding it
    let (done, heard) = std::sync::mpsc::channel();
    let root = folder.clone();
    std::thread::spawn(move || {
        let errors = [read_files(listed), read_folder(&root)];
        // a generated file that is a pipe is another one, and it is not waited for either
        let generated = interface_generator::files::FileGenerated {
            object_name: "pipe.xml",
            contents: "<node/>".to_owned(),
        };
        let distinct = interface_generator::files::files_distinct(&[generated], &root);
        let errors = errors.map(|read| read.map_err(|error| error.to_string()));
        let _ = done.send((errors, distinct));
    });
    let (errors, distinct) = heard
        .recv_timeout(std::time::Duration::from_secs(10))
        .unwrap();
    assert_eq!(distinct, ["pipe.xml"]);
    for read in errors {
        assert!(read.unwrap_err().contains("pipe.xml"));
    }
    fs::remove_dir_all(folder).unwrap();
}
