//! Speaks with voices as Piper publishes them, in one file. `BLINDTEXT_ORT` names the library of
//! ONNX Runtime and `BLINDTEXT_VOCES` a folder with them. They only run when asked:
//! `cargo test -p infrastructure_speech --features voices_by_hand --test piper_whole_voices`.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use application_layer::SpeechEngine;
use domain::Priority;
use infrastructure_speech::piper::ConfigurationPiper;
use infrastructure_speech::piper_engine::{ModelsDaniela, PartsModel, Piper};

/// «La ventana está abierta, el correo llegó hoy.», as eSpeak gives it.
const PHRASE: &str = "la bentˈana ɛstˈa aβjˈɛɾta, ɛl korrˈeo ʎeɣˈo ˈoɪ.";
/// The longest time that a phrase may take, far above any computer that can use these voices.
const PHRASE_WAIT: Duration = Duration::from_secs(30);
/// Far more bytes than the card of any voice has.
const LONGEST_CARD: u64 = 1 << 20;

// Every speaker of every voice says the phrase whole and sounding.
#[test]
fn whole_voices_speak() {
    let (library, folder) = (path_of("BLINDTEXT_ORT"), path_of("BLINDTEXT_VOCES"));
    let mut voices = 0;
    for entry in std::fs::read_dir(folder).unwrap() {
        let model = entry.unwrap().path();
        if model
            .extension()
            .is_none_or(|extension| extension != "onnx")
        {
            continue;
        }
        let speakers = count_speakers(&model).unwrap();
        let each = (0..speakers).map(|speaker| Some(i64::try_from(speaker).unwrap()));
        for speaker in each.chain((speakers == 0).then_some(None)) {
            speak(&library, &model, speaker);
            voices += 1;
        }
    }
    assert!(voices > 0, "there are no voices to try");
}

// Count the speakers of a card, which is never waited for.
fn count_speakers(model: &Path) -> std::io::Result<usize> {
    let json = ffi_linux::read_regular(&model.with_added_extension("json"), LONGEST_CARD)?;
    let card = ConfigurationPiper::from_json(&json);
    Ok(card.map_err(std::io::Error::other)?.speakers().len())
}

// A pipe in the place of a card fails at once.
#[test]
fn a_pipe_is_not_a_card() {
    let folder = tempfile::tempdir().unwrap();
    let model = folder.path().join("voice.onnx");
    let made = std::process::Command::new("mkfifo")
        .arg(model.with_added_extension("json"))
        .status();
    assert!(made.unwrap().success());
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || tell.send(count_speakers(&model).is_err()));
    assert_eq!(told.recv_timeout(Duration::from_secs(20)), Ok(true));
}

// Load a voice, say the phrase and check how long and how loud it is.
fn speak(library: &Path, model: &Path, speaker: Option<i64>) {
    let models = ModelsDaniela {
        library: library.to_owned(),
        json: model.with_added_extension("json").into(),
        parts: PartsModel::Whole {
            model: model.to_owned(),
            speaker,
        },
        threads: 2,
        tone: domain::DanielaPitch::default(),
        speed: domain::DanielaSpeed::default(),
        duration: domain::DanielaDuration::default(),
        accelerator: None,
    };
    let start = Instant::now();
    let mut engine = Piper::create_for_ipa(models)
        .unwrap_or_else(|error| panic!("{}: {error}", model.display()));
    let loaded = start.elapsed();
    let start = Instant::now();
    engine.start_ipa_adapted(PHRASE, Priority::Enqueue).unwrap();
    let (mut block, mut samples, mut first) = ([0.0_f32; 512], Vec::new(), None);
    loop {
        let chunk = engine.synthesize(&mut block).unwrap();
        if chunk.samples > 0 {
            first.get_or_insert_with(|| start.elapsed());
            samples.extend_from_slice(&block[..chunk.samples]);
        } else {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(start.elapsed() < PHRASE_WAIT, "{}", model.display());
        if chunk.completed_record {
            break;
        }
    }
    let length = u32::try_from(samples.len()).unwrap();
    let seconds = f64::from(length) / f64::from(engine.frequency());
    let loudest = samples
        .iter()
        .fold(0.0_f32, |most, sample| most.max(sample.abs()));
    eprintln!(
        "{} {speaker:?}: carga {loaded:?}, primer sonido {first:?}, {seconds:.2} s, pico {loudest:.2}",
        model.display()
    );
    assert!((1.5..6.0).contains(&seconds) && loudest > 0.05);
}

// What was asked for by its path has to be there.
fn path_of(name: &str) -> PathBuf {
    let path = PathBuf::from(std::env::var_os(name).unwrap_or_default());
    assert!(path.exists(), "{name} names something that is not there");
    path
}
