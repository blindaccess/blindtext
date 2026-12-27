//! Times when a long text starts to sound with Daniela, and whether it is complete.
//! usage: long_text ONNXRUNTIME VOICE_FOLDER RESULTS_FOLDER ROUNDS TEXT_NAME...
//! `SPEED=157 DURATION=73` are 375 words per minute. `OPENVINO=PLUGIN` uses the graphics card,
//! with its compiled programs in the folder `OPENVINO_CACHE`.
use std::path::Path;
use std::time::{Duration, Instant};

use application_layer::SpeechEngine;
use infrastructure_speech::{AcceleratorDaniela, ModelsDaniela, OpenVinoDevice, Piper};

const PARAGRAPH: &str = "La ventana está abierta, el correo llegó esta mañana. Los documentos están listos para firmar. El lector dice el nombre, el rol y el estado de cada control de la pantalla. ¿Querés guardar los cambios? Después de la reunión, el equipo decidió revisar otra vez los números del informe. ";

fn main() {
    let mut arguments = std::env::args().skip(1);
    let (library, voice) = (arguments.next().unwrap(), arguments.next().unwrap());
    let (folder, voice) = (arguments.next(), Path::new(&voice));
    let rounds: usize = arguments.next().unwrap().parse().unwrap();
    let wanted: Vec<_> = arguments.collect();
    let models = ModelsDaniela {
        library: library.into(),
        json: voice.join("es_AR-daniela-high.onnx.json"),
        serializer: voice.join("transmision/es_AR-daniela-high.encoder.onnx"),
        message_decoder: voice.join("transmision/es_AR-daniela-high.decoder.onnx"),
        threads: 2,
        tone: domain::DanielaPitch::default(),
        speed: percentage("SPEED").map_or_else(Default::default, |value| {
            domain::DanielaSpeed::new_item(value).unwrap()
        }),
        duration: percentage("DURATION").map_or_else(Default::default, |value| {
            domain::DanielaDuration::new_item(value).unwrap()
        }),
        accelerator: std::env::var_os("OPENVINO").map(|plugin| AcceleratorDaniela {
            library: plugin.into(),
            device: OpenVinoDevice::Gpu,
            cache: std::env::var_os("OPENVINO_CACHE").map(Into::into),
            on_fallback: || println!("left the card"),
        }),
    };
    let preparation = ffi_espeak::PreparationEspeak::new_with_chunk(60).unwrap();
    let mut engine = Piper::make(preparation, models).unwrap();
    let numbers: String = (0..260)
        .map(|n| format!("{},", 1_234_567 + n * 7_919))
        .collect();
    let texts = [
        ("short", "Guardar como, botón.".to_owned()),
        (
            "sentence",
            PARAGRAPH[..PARAGRAPH.find('.').unwrap() + 1].to_owned(),
        ),
        ("paragraph", PARAGRAPH.trim().to_owned()),
        ("page-900", PARAGRAPH.repeat(3).trim().to_owned()),
        (
            "page-2000",
            PARAGRAPH.repeat(6).chars().take(1_900).collect(),
        ),
        ("page-3000", PARAGRAPH.repeat(11).trim().to_owned()),
        ("numbers-2000", numbers[..2_000].to_owned()),
        ("no-marks-1900", "palabra larga ".repeat(135)),
    ];
    // A cut while the model prepares a text: how long the next phrase takes.
    println!("cut_after,next_first_ms");
    for (name, text) in wanted
        .iter()
        .any(|one| one == "cut")
        .then_some([
            (
                "sentence",
                PARAGRAPH[..PARAGRAPH.find('.').unwrap() + 1].to_owned(),
            ),
            ("page-900", PARAGRAPH.repeat(3)),
        ])
        .into_iter()
        .flatten()
    {
        let mut firsts: Vec<_> = (0..5)
            .map(|round| {
                engine
                    .launch(
                        &format!("Vuelta {round}, {text}"),
                        domain::Priority::Interrupt,
                    )
                    .unwrap();
                std::thread::sleep(Duration::from_millis(10));
                let start = Instant::now();
                engine
                    .launch(
                        &format!("Guardar {round}, botón."),
                        domain::Priority::Interrupt,
                    )
                    .unwrap();
                let first = listen(&mut engine, start, 1).0.as_millis();
                engine.cancel().unwrap();
                std::thread::sleep(Duration::from_millis(100));
                first
            })
            .collect();
        firsts.sort_unstable();
        println!("{name},{}", firsts[2]);
    }
    println!("text,bytes,first_ms,seconds,silence_ms,peak_mb");
    for (name, text) in texts {
        if !wanted.iter().any(|one| one == name) {
            continue;
        }
        // A different start each time, so the cache of phrases does not answer.
        let firsts: Result<Vec<_>, _> = ["Uno", "Dos", "Tres", "Seis", "Siete", "Ocho", "Diez"]
            .iter()
            .cycle()
            .take(rounds)
            .map(|word| {
                let start = Instant::now();
                let text = format!("{word}, {text}");
                engine
                    .launch(&text, domain::Priority::Interrupt)
                    .map_err(|error| format!("rejected: {error:?}"))?;
                let (first, _, _, failure) = listen(&mut engine, start, 1);
                engine.cancel().unwrap();
                failure.map_or(Ok(first.as_millis()), |failure| {
                    Err(format!("failed: {failure}"))
                })
            })
            .collect();
        let mut firsts = match firsts {
            Ok(firsts) => firsts,
            Err(problem) => {
                println!("{name},{},{problem}", text.len() + 6);
                continue;
            }
        };
        firsts.sort_unstable();
        let (mut seconds, mut silence) = (0.0, Duration::ZERO);
        if rounds < 5 && text.len() < 1_000 {
            engine.launch(&text, domain::Priority::Interrupt).unwrap();
            let (_, pcm, gaps, _) = listen(&mut engine, Instant::now(), usize::MAX);
            (seconds, silence) = (pcm.len() as f32 / 22_050.0, gaps);
            if let Some(folder) = &folder {
                save(&format!("{folder}/{name}.f32"), &pcm);
            }
        }
        println!(
            "{name},{},{},{seconds:.2},{},{}",
            text.len() + 6,
            firsts[rounds / 2],
            silence.as_millis(),
            peak()
        );
    }
}

// Reads the audio as fast as it arrives and compares its arrival with its playback.
fn listen(
    engine: &mut Piper,
    start: Instant,
    limit: usize,
) -> (Duration, Vec<f32>, Duration, Option<String>) {
    let (mut pcm, mut block) = (Vec::new(), [0.0_f32; 4096]);
    let (mut first, mut end, mut silence) = (None, start, Duration::ZERO);
    loop {
        match engine.synthesize(&mut block) {
            Ok(chunk) => {
                if chunk.samples > 0 {
                    let now = Instant::now();
                    if first.is_none() {
                        first = Some(now - start);
                        end = now;
                    }
                    silence += now.saturating_duration_since(end);
                    end = end.max(now) + Duration::from_secs_f64(chunk.samples as f64 / 22_050.0);
                    pcm.extend_from_slice(&block[..chunk.samples]);
                    if pcm.len() >= limit {
                        return (first.unwrap_or_default(), pcm, silence, None);
                    }
                } else if engine.without_activity() {
                    return (first.unwrap_or_default(), pcm, silence, None);
                } else {
                    std::thread::sleep(Duration::from_micros(500));
                }
            }
            Err(error) => {
                return (
                    first.unwrap_or_default(),
                    pcm,
                    silence,
                    Some(format!("{error:?}")),
                );
            }
        }
    }
}

fn save(path: &str, pcm: &[f32]) {
    let bytes: Vec<u8> = pcm.iter().flat_map(|sample| sample.to_le_bytes()).collect();
    std::fs::write(path, bytes).unwrap();
}

// The most memory that the process has used, in MB.
fn peak() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status
        .lines()
        .find(|line| line.starts_with("VmHWM"))
        .unwrap();
    line.split_whitespace()
        .nth(1)
        .unwrap()
        .parse::<u64>()
        .unwrap()
        / 1024
}

// A percentage from the environment.
fn percentage<T: std::str::FromStr>(name: &str) -> Option<T> {
    std::env::var(name).ok()?.parse().ok()
}
