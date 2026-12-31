//! Files that must not hide a whole voice.

use super::super::MOST_ENTRIES;
use super::*;

// A damaged zip with the name of a speaker does not take its place, and is told when it is alone.
#[test]
fn a_damaged_zip_does_not_hide_a_speaker() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path(), "duo Ana.zip", "not a zip");
    write(folder.path(), "duo.onnx", "x");
    write(folder.path(), "duo.onnx.json", card(&["Ana", "Luis"]));
    let shelf = look_for_voices(&[folder.path().to_owned()], None);
    assert_eq!(told(&shelf), [("duo Ana", None), ("duo Luis", None)]);
    for name in ["duo.onnx", "duo.onnx.json"] {
        fs::remove_file(folder.path().join(name)).unwrap();
    }
    let shelf = look_for_voices(&[folder.path().to_owned()], None);
    assert_eq!(told(&shelf), [("duo Ana", Some(&Lack::Damaged))]);
}

// A file with many speakers: the first ones come up one by one, and all of them are found by their names.
#[test]
fn every_speaker_is_found_by_its_name() {
    let folder = tempfile::tempdir().unwrap();
    let names: Vec<_> = (1..=9).map(|number| format!("voz{number}")).collect();
    let speakers: Vec<_> = names.iter().map(String::as_str).collect();
    write(folder.path(), "coro.onnx", "x");
    write(folder.path(), "coro.onnx.json", card(&speakers));
    let shelf = look_for_voices(&[folder.path().to_owned()], None);
    let listed = shelf.voices().iter().filter(|voice| voice.is_listed);
    assert_eq!((shelf.voices().len(), listed.count()), (9, 8));
    let last = shelf.voice("coro voz9").unwrap();
    assert!(!last.is_listed && last.saved_name().is_some());
    let Ok(VoiceSource::Piper { speaker, .. }) = &last.source else {
        panic!("{:?}", last.source);
    };
    assert_eq!(speaker.as_ref().map(|speaker| speaker.number), Some(8));
}

// The folder of the user has thousands of other files, and the voices of the package are still found.
#[test]
fn a_full_folder_does_not_hide_the_next_one() {
    let (full, package) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    for index in 0..MOST_ENTRIES {
        fs::write(full.path().join(format!(".{index}")), "").unwrap();
    }
    write(package.path(), "duo.onnx", "x");
    write(package.path(), "duo.onnx.json", card(&[]));
    let folders = [full.path().to_owned(), package.path().to_owned()];
    assert_eq!(told(&look_for_voices(&folders, None)), [("duo", None)]);
}
