//! Measures wall-clock cost of the phoneme wrapper, without queue or audio output.

#[path = "support/statistic.rs"]
mod statistic;
use statistic::percentile;

#[cfg(target_os = "linux")]
mod linux {
    use ffi_espeak::{EngineEspeak, PreparationEspeak};
    use std::error::Error;
    use std::ffi::CStr;
    use std::io::Write;
    use std::path::PathBuf;
    use std::time::Instant;

    const REPETITIONS: usize = 1000;
    const WARMUP: usize = 100;
    const TERM: &CStr = c"hola";
    const SENTENCE: &CStr = c"esta es una oración de prueba para las voces neuronales.";

    struct Capture {
        first_items: [(u64, usize); 2],
        samples: Vec<[(u64, usize); 2]>,
    }

    pub fn execute() -> Result<(), Box<dyn Error>> {
        let file_path = PathBuf::from(std::env::args_os().nth(1).ok_or("falta ruta csv")?);
        if !file_path.is_absolute() {
            return Err("la ruta csv debe ser absoluta".into());
        }
        let file_item = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(file_path)?;
        let preparation = PreparationEspeak::new_instance()?;
        let threadlet = std::thread::Builder::new()
            .name("hilo_fonemas_medir".into())
            .spawn(move || capture_record(&mut preparation.adopt()))?;
        let capture = threadlet
            .join()
            .map_err(|_| std::io::Error::other("fonemas.hilo_fallido"))??;
        let mut output_result = std::io::BufWriter::new(file_item);
        writeln!(
            output_result,
            "etapa,indice,palabra_ns,palabra_bytes,oracion_ns,oracion_bytes"
        )?;
        writeln!(
            output_result,
            "primera,0,{},{},{},{}",
            capture.first_items[0].0,
            capture.first_items[0].1,
            capture.first_items[1].0,
            capture.first_items[1].1
        )?;
        for (item_index, demonstration) in capture.samples.iter().enumerate() {
            writeln!(
                output_result,
                "caliente,{item_index},{},{},{},{}",
                demonstration[0].0, demonstration[0].1, demonstration[1].0, demonstration[1].1
            )?;
        }
        output_result.flush()?;
        for (item_index, object_name) in ["palabra", "oracion"].into_iter().enumerate() {
            let mut timing_values: Vec<_> =
                capture.samples.iter().map(|m| m[item_index].0).collect();
            timing_values.sort_unstable();
            let p50 = super::percentile(&timing_values, 50).ok_or("sin p50")?;
            let p95 = super::percentile(&timing_values, 95).ok_or("sin p95")?;
            let p99 = super::percentile(&timing_values, 99).ok_or("sin p99")?;
            println!(
                "fonemas {object_name} repeticiones {REPETITIONS} calentamiento {WARMUP} p50_ns {p50} p95_ns {p95} p99_ns {p99} min_ns {} max_ns {} primera_ns {} bytes {}",
                timing_values[0],
                timing_values[timing_values.len() - 1],
                capture.first_items[item_index].0,
                capture.first_items[item_index].1
            );
        }
        Ok(())
    }

    fn capture_record(engine: &mut EngineEspeak) -> Result<Capture, std::io::Error> {
        let mut destination = [0; 16_384];
        let first_items = [
            measure(engine, TERM, &mut destination)?,
            measure(engine, SENTENCE, &mut destination)?,
        ];
        for _ in 0..WARMUP {
            measure(engine, TERM, &mut destination)?;
            measure(engine, SENTENCE, &mut destination)?;
        }
        let mut samples = Vec::with_capacity(REPETITIONS);
        for item_index in 0..REPETITIONS {
            // Alternates the order so as not to always favor the same position in the pair.
            let couple = if item_index.is_multiple_of(2) {
                [
                    measure(engine, TERM, &mut destination)?,
                    measure(engine, SENTENCE, &mut destination)?,
                ]
            } else {
                let sentence = measure(engine, SENTENCE, &mut destination)?;
                [measure(engine, TERM, &mut destination)?, sentence]
            };
            if couple[0].1 != first_items[0].1 || couple[1].1 != first_items[1].1 {
                return Err(std::io::Error::other("fonemas.longitud_inestable"));
            }
            samples.push(couple);
        }
        Ok(Capture {
            first_items,
            samples,
        })
    }

    fn measure(
        engine: &mut EngineEspeak,
        spoken_text: &CStr,
        destination: &mut [u8],
    ) -> Result<(u64, usize), std::io::Error> {
        let startup_state = Instant::now();
        let sequence_length = engine
            .phonemize(spoken_text, destination, || true)
            .map_err(std::io::Error::other)?;
        let ns =
            u64::try_from(startup_state.elapsed().as_nanos()).map_err(std::io::Error::other)?;
        if sequence_length == 0 {
            return Err(std::io::Error::other("fonemas.resultado_vacio"));
        }
        Ok((ns, sequence_length))
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}

#[cfg(not(target_os = "linux"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = percentile(&[], 50);
    Err("fonemas.requiere_linux".into())
}
