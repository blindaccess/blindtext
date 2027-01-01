//! Voices that would be taken for another thing, or in part.

use super::*;

// A voice of RHVoice called like an engine is told, because the preferences would open the engine.
#[test]
fn a_voice_called_like_an_engine_is_not_offered() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path(), "es/language.info", SPANISH);
    write(folder.path(), "mateo/voice.info", MATEO);
    for name in ["espeak", "Daniela"] {
        let card = MATEO.replace("Mateo", name);
        write(folder.path(), &format!("{name}/voice.info"), card);
    }
    let shelf = look_for_voices(&[folder.path().to_owned()], None);
    let expected = [
        ("Daniela (RHVoice)", Some(&Lack::Name)),
        ("espeak (RHVoice)", Some(&Lack::Name)),
        ("Mateo", None),
    ];
    assert_eq!(told(&shelf), expected);
}

// A zip whose list hides some files is not unpacked in part.
#[test]
fn a_zip_with_a_short_list_is_damaged() {
    let files = [("mateo/voice.info", MATEO), ("mateo/data", "data")];
    let whole = zip(&files);
    let (one, all) = (zip(&files[..1]), whole.len());
    // the end of the list counts only the first file and its record
    let mut short = whole.clone();
    short[all - 14..all - 6].copy_from_slice(&one[one.len() - 14..one.len() - 6]);
    for (file, expected) in [(&short, Some(&Lack::Damaged)), (&whole, None)] {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path(), "es/language.info", SPANISH);
        fs::write(folder.path().join("mateo.zip"), file).unwrap();
        let shelf = look_for_voices(&[folder.path().to_owned()], None);
        assert_eq!(shelf.voices()[0].source.as_ref().err(), expected);
    }
}

// A file with the name that the folder of a zip would have is told, and the voice comes when it goes.
#[test]
fn a_file_in_the_place_of_a_voice_is_told() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path(), "es/language.info", SPANISH);
    write(folder.path(), "Ana.zip", zip(&[("voice.info", MATEO)]));
    write(folder.path(), "Ana", "notes");
    let look = || look_for_voices(&[folder.path().to_owned()], None);
    assert_eq!(told(&look()), [("Ana", Some(&Lack::Place))]);
    let note = folder.path().join("Ana");
    assert_eq!(fs::read_to_string(&note).unwrap(), "notes");
    fs::rename(&note, folder.path().join("notes")).unwrap();
    assert_eq!(told(&look()), [("Mateo", None)]);
}

// Two parts speak with only one voice, so several people are taken from the whole model, or told apart.
#[test]
fn several_speakers_are_taken_from_the_whole_model() {
    let folder = tempfile::tempdir().unwrap();
    let name = "es_ES-duo-medium";
    write(
        folder.path(),
        &format!("{name}.onnx.json"),
        card(&["Ana", "Luis"]),
    );
    for part in ["encoder", "decoder"] {
        write(
            folder.path(),
            &format!("transmision/{name}.{part}.onnx"),
            "x",
        );
    }
    let look = || look_for_voices(&[folder.path().to_owned()], None);
    assert_eq!(told(&look()), [("duo", Some(&Lack::Unsupported))]);
    write(folder.path(), &format!("{name}.onnx"), "x");
    assert_eq!(told(&look()), [("duo Ana", None), ("duo Luis", None)]);
}
