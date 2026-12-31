//! Looks for voices in folders made here, as somebody would leave them.

use std::fs;
use std::path::{Path, PathBuf};

use miniz_oxide::deflate::compress_to_vec;

use super::archive::checksum;
use super::look_for_voices;
use application_layer::voice_choice::{Lack, Speaker, VoiceShelf, VoiceSource};

mod hidden;
mod refused;

const MATEO: &str = "name=Mateo\nlanguage=Spanish\ngender=male\n";
const SPANISH: &str = "name=Spanish\ndata_only=true\n";

// Write a file and the folders that it needs.
fn write(folder: &Path, name: &str, contents: impl AsRef<[u8]>) {
    let path = folder.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

// The card of a voice of Piper with these speakers.
fn card(speakers: &[&str]) -> String {
    let names: Vec<_> = (0..)
        .zip(speakers)
        .map(|(number, name)| format!("\"{name}\":{number}"))
        .collect();
    format!(
        r#"{{"audio":{{"sample_rate":22050}},"espeak":{{"voice":"es"}},"num_symbols":256,
        "num_speakers":{},"speaker_id_map":{{{}}},"phoneme_id_map":{{"_":[0],"^":[1],"$":[2]}}}}"#,
        speakers.len().max(1),
        names.join(",")
    )
}

// Pack files as a zip does, every other one without deflating it.
fn zip(files: &[(&str, &str)]) -> Vec<u8> {
    let (mut packed, mut list) = (Vec::new(), Vec::new());
    for (index, (name, contents)) in files.iter().enumerate() {
        let deflated = index % 2 == 0 && !name.ends_with('/');
        let body = if deflated {
            compress_to_vec(contents.as_bytes(), 6)
        } else {
            contents.as_bytes().to_vec()
        };
        let place = u32::try_from(packed.len()).unwrap();
        let mut common = vec![20, 0, 0, 0, if deflated { 8 } else { 0 }, 0, 0, 0, 0, 0];
        common.extend(checksum(contents.as_bytes()).to_le_bytes());
        for length in [body.len(), contents.len()] {
            common.extend(u32::try_from(length).unwrap().to_le_bytes());
        }
        common.extend(u16::try_from(name.len()).unwrap().to_le_bytes());
        common.extend([0, 0]);
        packed.extend(b"PK\x03\x04".iter().chain(&common).chain(name.as_bytes()));
        packed.extend(body);
        list.extend(b"PK\x01\x02\x14\x00".iter().chain(&common).chain(&[0; 10]));
        list.extend(place.to_le_bytes().iter().chain(name.as_bytes()));
    }
    let count = u16::try_from(files.len()).unwrap().to_le_bytes();
    let place = u32::try_from(packed.len()).unwrap().to_le_bytes();
    let length = u32::try_from(list.len()).unwrap().to_le_bytes();
    let end = [
        b"PK\x05\x06\0\0\0\0".as_slice(),
        &count,
        &count,
        &length,
        &place,
        &[0, 0],
    ];
    [packed, list, end.concat()].concat()
}

// Each voice by its name, and what it lacks if it is not whole.
fn told(shelf: &VoiceShelf) -> Vec<(&str, Option<&Lack>)> {
    let voices = shelf.voices().iter();
    voices
        .map(|voice| (voice.name.as_str(), voice.source.as_ref().err()))
        .collect()
}

// The two files of Piper as they are downloaded, loose or in a folder, with one voice per speaker.
#[test]
fn piper_voices_are_taken_as_downloaded() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path(), "es_ES-davefx-medium.onnx", "x");
    write(folder.path(), "es_ES-davefx-medium.onnx.json", card(&[]));
    write(folder.path(), "nueva/es_ES-sharvard-medium.onnx", "x");
    write(
        folder.path(),
        "nueva/es_ES-sharvard-medium.onnx.json",
        card(&["M", "F"]),
    );
    write(
        folder.path(),
        "es_AR-daniela-high/es_AR-daniela-high.onnx.json",
        card(&[]),
    );
    for part in ["encoder", "decoder"] {
        let name = format!("es_AR-daniela-high/transmision/es_AR-daniela-high.{part}.onnx");
        write(folder.path(), &name, "x");
    }
    let shelf = look_for_voices(&[folder.path().to_owned()], None);
    let expected = ["daniela", "davefx", "sharvard F", "sharvard M"].map(|name| (name, None));
    assert_eq!(told(&shelf), expected);
    let source = |name: &str| shelf.voice(name).unwrap().source.clone().unwrap();
    assert!(matches!(
        source("SHARVARD f"),
        VoiceSource::Piper {
            speaker: Some(Speaker { number: 1, name }),
            ..
        } if name == "F"
    ));
    assert!(matches!(
        source("davefx"),
        VoiceSource::Piper { speaker: None, .. }
    ));
    assert!(matches!(source("daniela"), VoiceSource::PiperSplit { .. }));
}

// What is missing is told by its name, and one voice that fails does not hide the others.
#[test]
fn an_incomplete_voice_says_what_it_lacks() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path(), "es_ES-uno-medium.onnx", "x");
    write(folder.path(), "es_ES-dos-medium.onnx.json", card(&[]));
    write(folder.path(), "es_ES-tres-medium.onnx", "x");
    write(folder.path(), "es_ES-tres-medium.onnx.json", "{}");
    write(folder.path(), "mateo/voice.info", MATEO);
    write(folder.path(), "roto.zip", "PK");
    write(folder.path(), ".bajando.onnx", "x");
    let shelf = look_for_voices(&[folder.path().to_owned()], None);
    let file = |name: &str| Lack::File(name.to_owned());
    assert_eq!(
        told(&shelf),
        [
            ("dos", Some(&file("es_ES-dos-medium.onnx"))),
            ("Mateo", Some(&Lack::Language("Spanish".to_owned()))),
            ("roto", Some(&Lack::Damaged)),
            ("tres", Some(&Lack::Unsupported)),
            ("uno", Some(&file("es_ES-uno-medium.onnx.json"))),
        ]
    );
}

// The zips of RHVoice are unpacked once, and its language may be in another one or installed.
#[test]
fn rhvoice_zips_are_unpacked() {
    let folder = tempfile::tempdir().unwrap();
    let system = tempfile::tempdir().unwrap();
    let voice = zip(&[
        ("voice.info", MATEO),
        ("16000/", ""),
        ("16000/voice.data", "abc"),
    ]);
    write(folder.path(), "Mateo-v4.zip", &voice);
    let language = zip(&[("./language.info", SPANISH), ("Leeme/ES.txt", "texto")]);
    write(system.path(), "languages/Spanish/language.info", SPANISH);
    let shelf = look_for_voices(&[folder.path().to_owned()], Some(system.path()));
    assert_eq!(told(&shelf), [("Mateo", None)]);
    assert_eq!(shelf.rhvoice().resources, [folder.path().join("Mateo-v4")]);
    let data = folder.path().join("Mateo-v4/16000/voice.data");
    assert_eq!(fs::read_to_string(&data).unwrap(), "abc");

    fs::write(&data, "igual").unwrap();
    write(folder.path(), "Spanish.ZIP", &language);
    let shelf = look_for_voices(&[folder.path().to_owned()], None);
    assert_eq!(told(&shelf), [("Mateo", None)]);
    assert_eq!(
        shelf.rhvoice().resources,
        ["Spanish", "Mateo-v4"].map(|name| folder.path().join(name))
    );
    assert_eq!(fs::read_to_string(&data).unwrap(), "igual");
}

// A voice that is already installed is not given twice.
#[test]
fn an_installed_voice_is_not_repeated() {
    let folder = tempfile::tempdir().unwrap();
    let system = tempfile::tempdir().unwrap();
    for root in [folder.path(), system.path()] {
        write(root, "languages/Spanish/language.info", SPANISH);
        write(root, "voices/Mateo/voice.info", MATEO);
    }
    let shelf = look_for_voices(&[folder.path().to_owned()], Some(system.path()));
    assert_eq!(told(&shelf), [("Mateo", None)]);
    assert_eq!(shelf.rhvoice().resources, Vec::<PathBuf>::new());
}

// Two files of the same voice keep their whole names, because the short one would be of both.
#[test]
fn two_qualities_of_a_voice_have_different_names() {
    let folder = tempfile::tempdir().unwrap();
    for name in ["es_MX-ald-medium", "es_MX-ald-low"] {
        write(folder.path(), &format!("{name}.onnx"), "x");
        write(folder.path(), &format!("{name}.onnx.json"), card(&[]));
    }
    let shelf = look_for_voices(&[folder.path().to_owned()], None);
    assert_eq!(
        told(&shelf),
        [("es_MX-ald-low", None), ("es_MX-ald-medium", None)]
    );
}

// The voice that was saved is the same one after another quality of it comes or goes.
#[test]
fn a_saved_name_outlives_the_other_qualities() {
    let folder = tempfile::tempdir().unwrap();
    let add = |name: &str| {
        write(folder.path(), &format!("{name}.onnx"), "x");
        write(folder.path(), &format!("{name}.onnx.json"), card(&[]));
    };
    let model_of = |name: &str| {
        let shelf = look_for_voices(&[folder.path().to_owned()], None);
        match shelf.voice(name)?.source.clone() {
            Ok(VoiceSource::Piper { model, .. }) => Some(model),
            _ => None,
        }
    };
    add("es_MX-ald-medium");
    let medium = Some(folder.path().join("es_MX-ald-medium.onnx"));
    assert_eq!(model_of("ald"), medium);
    let shelf = look_for_voices(&[folder.path().to_owned()], None);
    let saved = shelf.voice("ald").unwrap().saved_name().unwrap();
    add("es_MX-ald-low");
    assert_eq!(model_of(saved.as_text()), medium);
    assert_eq!(model_of("es_mx-ald-medium"), medium);
    // what somebody wrote by hand is still a voice of that name
    assert!(model_of("ald").is_some());
    fs::remove_file(folder.path().join("es_MX-ald-low.onnx")).unwrap();
    // what is left of the other one does not take the short name from the whole one
    assert_eq!(model_of("ald"), medium);
    fs::remove_file(folder.path().join("es_MX-ald-low.onnx.json")).unwrap();
    assert_eq!(model_of("es_MX-ald-medium"), medium);
    assert_eq!(model_of("es_MX-ald-low"), None);
}

// A card that somebody left alone does not hide the whole voice, whichever folder comes first.
#[test]
fn a_whole_copy_of_a_voice_wins() {
    const NAME: &str = "es_AR-daniela-high";
    for (whole, alone) in [("a", "z"), ("z", "a")] {
        let folder = tempfile::tempdir().unwrap();
        // both are in one folder, so that their names decide the order
        let model = folder.path().join(whole).join(format!("{NAME}.onnx"));
        for copy in [whole, alone] {
            write(
                folder.path(),
                &format!("{copy}/{NAME}.onnx.json"),
                card(&["M", "F"]),
            );
        }
        fs::write(&model, "x").unwrap();
        // a link to nowhere is not a model
        let broken = folder.path().join(alone).join(format!("{NAME}.onnx"));
        std::os::unix::fs::symlink("nowhere", &broken).unwrap();
        let shelf = look_for_voices(&[folder.path().to_owned()], None);
        assert_eq!(told(&shelf), [("daniela F", None), ("daniela M", None)]);
        let source = shelf.voice("daniela F").unwrap().source.clone();
        assert!(matches!(source, Ok(VoiceSource::Piper { model: found, .. }) if found == model));
        fs::remove_file(&broken).unwrap();
        // two whole copies are the same voice, with its short name
        write(folder.path(), &format!("{alone}/{NAME}.onnx"), "x");
        let shelf = look_for_voices(&[folder.path().to_owned()], None);
        assert_eq!(told(&shelf), [("daniela F", None), ("daniela M", None)]);
    }
}

// RHVoice gets the copy of a voice whose language is there, which is the one that is offered.
#[test]
fn rhvoice_gets_the_copy_that_can_speak() {
    let system = tempfile::tempdir().unwrap();
    write(system.path(), "languages/Spanish/language.info", SPANISH);
    let broken = MATEO.replace("Spanish", "Nowhere");
    for (good, bad) in [("a", "z"), ("z", "a")] {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path(), &format!("{good}/voice.info"), MATEO);
        write(folder.path(), &format!("{bad}/voice.info"), &broken);
        let shelf = look_for_voices(&[folder.path().to_owned()], Some(system.path()));
        assert_eq!(told(&shelf), [("Mateo", None)]);
        assert_eq!(shelf.rhvoice().resources, [folder.path().join(good)]);
    }
}

// A file does not take the name of an engine, and one whose name cannot be saved says so.
#[test]
fn every_name_can_be_saved_and_is_of_one_voice() {
    let folder = tempfile::tempdir().unwrap();
    let (fits, long) = ("a".repeat(63), "b".repeat(64));
    let files = [
        "es_ES-mixta-medium",
        "es_ES-daniela-low",
        "espeak",
        &fits,
        &long,
    ];
    for name in files {
        write(folder.path(), &format!("{name}.onnx"), "x");
        write(folder.path(), &format!("{name}.onnx.json"), card(&[]));
    }
    let shelf = look_for_voices(&[folder.path().to_owned()], None);
    let expected = [
        (fits.as_str(), None),
        (long.as_str(), Some(&Lack::Name)),
        ("es_ES-daniela-low", None),
        ("es_ES-mixta-medium", None),
        ("espeak.onnx", None),
    ];
    assert_eq!(told(&shelf), expected);
    for (name, _) in expected.iter().filter(|(_, lack)| lack.is_none()) {
        let saved = shelf.voice(name).unwrap().saved_name().unwrap();
        assert_eq!(saved.as_text(), *name);
    }
}

// A zip never writes outside its folder, and one that is cut or changed leaves nothing behind.
#[test]
fn a_bad_zip_leaves_nothing() {
    let good = zip(&[("voice.info", MATEO), ("dato", "abcdef")]);
    let mut changed = good.clone();
    let place = good
        .windows(6)
        .position(|bytes| bytes == b"abcdef")
        .unwrap();
    changed[place] = b'z';
    let mut bad = vec![
        changed,
        zip(&[("../fuera", "x")]),
        zip(&[("/tmp/fuera", "x")]),
        zip(&[("a", "x"), ("a", "y")]),
        zip(&[("datos/", ""), ("datos/", "")]),
        zip(&[("datos/", "x")]),
        zip_that_counts(1),
        zip_that_counts(3),
    ];
    bad.extend(
        (0..good.len())
            .step_by(7)
            .map(|length| good[..length].to_vec()),
    );
    for contents in bad {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path(), "voz.zip", contents);
        let shelf = look_for_voices(&[folder.path().to_owned()], None);
        assert_eq!(told(&shelf), [("voz", Some(&Lack::Damaged))]);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }
}

// The zip of a voice whose end says another number of files.
fn zip_that_counts(count: u8) -> Vec<u8> {
    let mut bytes = zip(&[("voice.info", MATEO), ("datos/dato", "abcdef")]);
    let end = bytes.len() - 22;
    (bytes[end + 8], bytes[end + 10]) = (count, count);
    bytes
}

// A folder of the user stays, although it has the name that an unpacking could take.
#[test]
fn unpacking_only_deletes_what_it_made() {
    let folder = tempfile::tempdir().unwrap();
    let note = ".unpacking-Mateo/nota";
    write(folder.path(), note, "mía");
    write(folder.path(), "Mateo.zip", "no es un zip");
    let look = || look_for_voices(&[folder.path().to_owned()], None);
    assert_eq!(told(&look()), [("Mateo", Some(&Lack::Damaged))]);
    // the right file is taken when it comes, and two searches at once do not fight for it
    write(folder.path(), "Mateo.zip", zip_that_counts(2));
    std::thread::scope(|scope| {
        for shelf in [scope.spawn(look), scope.spawn(look)] {
            assert_eq!(
                told(&shelf.join().unwrap()),
                [("Mateo", Some(&Lack::Language("Spanish".into())))]
            );
        }
    });
    assert_eq!(fs::read_to_string(folder.path().join(note)).unwrap(), "mía");
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 3);
}

// A comment may say anything, also the letters of the end of the list.
#[test]
fn a_zip_may_have_a_comment() {
    // the second one is a whole end, of a list without files
    let empty_end = [b"PK\x05\x06".as_slice(), &[0; 18]].concat();
    for comment in [b"PK\x05\x06 una voz que se descarga", empty_end.as_slice()] {
        let folder = tempfile::tempdir().unwrap();
        let mut bytes = zip_that_counts(2);
        let place = bytes.len() - 2;
        bytes[place] = u8::try_from(comment.len()).unwrap();
        bytes.extend(comment);
        write(folder.path(), "Mateo.zip", bytes);
        let shelf = look_for_voices(&[folder.path().to_owned()], None);
        assert_eq!(shelf.voices().len(), 1);
        assert!(folder.path().join("Mateo/datos/dato").exists());
    }
}
