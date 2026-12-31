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

    /// The time and the bytes of the word and of the sentence.
    type Pair = [(u64, usize); 2];

    struct Capture {
        first: Pair,
        samples: Vec<Pair>,
    }

    pub fn execute() -> Result<(), Box<dyn Error>> {
        let path = PathBuf::from(std::env::args_os().nth(1).ok_or("falta ruta csv")?);
        if !path.is_absolute() {
            return Err("la ruta csv debe ser absoluta".into());
        }
        let file = std::fs::File::create_new(path)?;
        let preparation = PreparationEspeak::new()?;
        let capture = std::thread::Builder::new()
            .name("hilo_fonemas_medir".into())
            .spawn(move || capture_record(&mut preparation.adopt()))?
            .join()
            .map_err(|_| std::io::Error::other("fonemas.hilo_fallido"))??;
        write_csv(file, &capture)?;
        tell(&capture)
    }

    fn write_csv(file: std::fs::File, capture: &Capture) -> Result<(), std::io::Error> {
        let mut output = std::io::BufWriter::new(file);
        writeln!(
            output,
            "etapa,indice,palabra_ns,palabra_bytes,oracion_ns,oracion_bytes"
        )?;
        let first = std::iter::once(("primera", 0, &capture.first));
        let warm = capture.samples.iter().zip(0..);
        let warm = warm.map(|(pair, index)| ("caliente", index, pair));
        for (stage, index, [word, sentence]) in first.chain(warm) {
            writeln!(
                output,
                "{stage},{index},{},{},{},{}",
                word.0, word.1, sentence.0, sentence.1
            )?;
        }
        output.flush()
    }

    fn tell(capture: &Capture) -> Result<(), Box<dyn Error>> {
        for (index, name) in ["palabra", "oracion"].into_iter().enumerate() {
            let mut times: Vec<_> = capture.samples.iter().map(|pair| pair[index].0).collect();
            times.sort_unstable();
            let at = |percent| super::percentile(&times, percent).ok_or("sin percentil");
            let (first, bytes) = capture.first[index];
            println!(
                "fonemas {name} repeticiones {REPETITIONS} calentamiento {WARMUP} p50_ns {} p95_ns {} p99_ns {} min_ns {} max_ns {} primera_ns {first} bytes {bytes}",
                at(50)?,
                at(95)?,
                at(99)?,
                times[0],
                times[times.len() - 1]
            );
        }
        Ok(())
    }

    fn capture_record(engine: &mut EngineEspeak) -> Result<Capture, std::io::Error> {
        let mut destination = [0; 16_384];
        let first = measure_pair(engine, &mut destination, false)?;
        for _ in 0..WARMUP {
            measure_pair(engine, &mut destination, false)?;
        }
        let mut samples = Vec::with_capacity(REPETITIONS);
        for index in 0..REPETITIONS {
            // Alternates the order so as not to always favor the same position in the pair.
            let pair = measure_pair(engine, &mut destination, !index.is_multiple_of(2))?;
            if pair.map(|one| one.1) != first.map(|one| one.1) {
                return Err(std::io::Error::other("fonemas.longitud_inestable"));
            }
            samples.push(pair);
        }
        Ok(Capture { first, samples })
    }

    /// Measures both texts, in either order.
    fn measure_pair(
        engine: &mut EngineEspeak,
        destination: &mut [u8],
        sentence_first: bool,
    ) -> Result<Pair, std::io::Error> {
        if sentence_first {
            let sentence = measure(engine, SENTENCE, destination)?;
            return Ok([measure(engine, TERM, destination)?, sentence]);
        }
        let word = measure(engine, TERM, destination)?;
        Ok([word, measure(engine, SENTENCE, destination)?])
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
