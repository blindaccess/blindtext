//! Experimental offline generator: libonnxruntime, voice folder and new directory.
#![forbid(unsafe_code)]
#[cfg(target_os = "linux")]
#[path = "package_daniela/inventory.rs"]
mod inventory;
#[cfg(target_os = "linux")]
mod linux {
    use application_layer::SpeechEngine;
    use domain::Priority;
    use infrastructure_speech::piper_engine::{ModelsDaniela, PartsModel, Piper};
    use std::collections::{BTreeMap, BTreeSet};
    use std::error::Error;
    use std::fs::{self, File, OpenOptions};
    use std::io::{self, BufWriter, Write};
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};
    type Outcome<T> = Result<T, Box<dyn Error>>;
    const TIMEOUT: Duration = Duration::from_secs(30);
    const MAX_SAMPLES: usize = 22_050 * 60;

    fn models(library: PathBuf, voice: &Path) -> ModelsDaniela {
        ModelsDaniela {
            library,
            json: voice.join("es_AR-daniela-high.onnx.json").into(),
            parts: PartsModel::Split {
                encoder: voice.join("transmision/es_AR-daniela-high.encoder.onnx"),
                decoder: voice.join("transmision/es_AR-daniela-high.decoder.onnx"),
            },
            threads: 2,
            tone: domain::DanielaPitch::default(),
            speed: domain::DanielaSpeed::default(),
            duration: domain::DanielaDuration::default(),
            accelerator: None,
        }
    }
    fn synthesize(engine: &mut Piper, spoken_text: &str) -> Outcome<Vec<f32>> {
        if spoken_text.trim().is_empty() {
            return Err(io::Error::other("texto vacío").into());
        }
        engine.launch(spoken_text, Priority::Enqueue)?;
        let pcm = drain_contents(engine)?;
        validate_pcm(&pcm)?;
        Ok(pcm)
    }
    fn drain_contents(engine: &mut Piper) -> Outcome<Vec<f32>> {
        let upper_bound = Instant::now() + TIMEOUT;
        let mut pcm = Vec::new();
        let mut block_segment = [0.0; 4096];
        loop {
            if Instant::now() >= upper_bound {
                return Err(io::Error::other("plazo por frase agotado").into());
            }
            let audio_chunk = engine.synthesize(&mut block_segment)?;
            if pcm.len() + audio_chunk.samples > MAX_SAMPLES {
                return Err(io::Error::other("PCM excede tope").into());
            }
            pcm.extend_from_slice(&block_segment[..audio_chunk.samples]);
            if audio_chunk.completed_record {
                break;
            }
            if audio_chunk.samples == 0 {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        Ok(pcm)
    }
    fn validate_pcm(pcm: &[f32]) -> Outcome<()> {
        if pcm.is_empty() || pcm.iter().any(|v| !v.is_finite()) || !pcm.iter().any(|v| *v != 0.0) {
            return Err(io::Error::other("PCM vacío, no finito o solo ceros").into());
        }
        Ok(())
    }
    fn file_item(dir: &Path, object_name: &str) -> Outcome<BufWriter<File>> {
        Ok(BufWriter::new(
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(dir.join(object_name))?,
        ))
    }
    fn author(engine: &mut Piper, dir: &Path) -> Outcome<(usize, usize)> {
        let entries = super::inventory::inventory()?;
        let mut key_codes = BTreeSet::new();
        let mut cache = BTreeMap::<String, (u64, usize)>::new();
        let mut pcm = file_item(dir, "audio.f32le")?;
        let mut item_index = file_item(dir, "indice.tsv")?;
        writeln!(item_index, "clave\toffset_muestras\tlongitud_muestras")?;
        let mut offset = 0_u64;
        for input_entry in &entries {
            if !key_codes.insert(&input_entry.keycode) {
                return Err(io::Error::other("clave duplicada").into());
            }
            let item_position =
                item_position(engine, &mut cache, &mut pcm, &mut offset, input_entry)?;
            writeln!(
                item_index,
                "{}\t{}\t{}",
                input_entry.keycode, item_position.0, item_position.1
            )?;
        }
        close_files(&mut pcm, &mut item_index)?;
        Ok((entries.len(), cache.len()))
    }
    fn close_files(pcm: &mut BufWriter<File>, item_index: &mut BufWriter<File>) -> Outcome<()> {
        pcm.flush()?;
        item_index.flush()?;
        Ok(())
    }
    fn item_position(
        engine: &mut Piper,
        cache: &mut BTreeMap<String, (u64, usize)>,
        pcm: &mut BufWriter<File>,
        offset: &mut u64,
        input_entry: &super::inventory::Input,
    ) -> Outcome<(u64, usize)> {
        if let Some(item_position) = cache.get(&input_entry.spoken_text) {
            return Ok(*item_position);
        }
        let samples = synthesize(engine, &input_entry.spoken_text)
            .map_err(|e| io::Error::other(format!("{}: {e}", input_entry.keycode)))?;
        let item_position = (*offset, samples.len());
        for demonstration in &samples {
            pcm.write_all(&demonstration.to_le_bytes())?;
        }
        *offset = offset
            .checked_add(samples.len() as u64)
            .ok_or_else(|| io::Error::other("offset excedido"))?;
        cache.insert(input_entry.spoken_text.clone(), item_position);
        Ok(item_position)
    }
    fn publish_manifest(
        output_result: &Path,
        frequency: u32,
        key_codes: usize,
        texts: usize,
    ) -> Outcome<()> {
        let mut manifest = file_item(output_result, "manifiesto.tmp")?;
        writeln!(
            manifest,
            "version_formato=1\nvoz=es_AR-daniela-high\nformato=f32le\ncanales=1\nfrecuencia_hz={frequency}\nclaves={key_codes}\ntextos_unicos={texts}"
        )?;
        manifest.flush()?;
        manifest.into_inner()?.sync_all()?;
        fs::rename(
            output_result.join("manifiesto.tmp"),
            output_result.join("manifiesto.txt"),
        )?;
        Ok(())
    }
    pub fn execute() -> Outcome<()> {
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        if args.len() != 3 {
            return Err(io::Error::other(
                "uso: generar_paquete_daniela LIBONNXRUNTIME CARPETA_VOZ DIRECTORIO_NUEVO",
            )
            .into());
        }
        let output_result = PathBuf::from(&args[2]);
        let preparation = ffi_espeak::PreparationEspeak::new_with_chunk(60)?;
        let mut engine = Piper::make(
            preparation,
            models(PathBuf::from(&args[0]), Path::new(&args[1])),
        )?;
        let frequency = engine.frequency();
        fs::DirBuilder::new().mode(0o700).create(&output_result)?;
        let (key_codes, texts) = author(&mut engine, &output_result)?;
        publish_manifest(&output_result, frequency, key_codes, texts)
    }
}
#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}
#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Este generador requiere Linux");
    std::process::exit(1);
}
