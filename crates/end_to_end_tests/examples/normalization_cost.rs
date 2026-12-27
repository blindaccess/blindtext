//! Measures normalizing sentences with a bounded writer. `normalization_cost /ruta.csv
//! [--ampliado]`.

#[path = "support/normalization_corpus.rs"]
mod corpus;
#[path = "support/statistic.rs"]
mod statistic;
use std::fmt;

const MAX_OUTPUT: usize = 4096;
const REPETITIONS: usize = 1000;
const WARMUP: usize = 100;
const HISTORICAL: usize = 3;

struct Writer {
    bytes: [u8; MAX_OUTPUT],
    sequence_length: usize,
    surpassed: bool,
}
impl Writer {
    fn new_item() -> Self {
        Self {
            bytes: [0; MAX_OUTPUT],
            sequence_length: 0,
            surpassed: false,
        }
    }
    fn clean_up(&mut self) {
        self.sequence_length = 0;
        self.surpassed = false;
    }
}
impl fmt::Write for Writer {
    fn write_str(&mut self, spoken_text: &str) -> fmt::Result {
        let Some(end_point) = self.sequence_length.checked_add(spoken_text.len()) else {
            self.surpassed = true;
            return Err(fmt::Error);
        };
        if end_point > MAX_OUTPUT {
            self.surpassed = true;
            return Err(fmt::Error);
        }
        self.bytes[self.sequence_length..end_point].copy_from_slice(spoken_text.as_bytes());
        self.sequence_length = end_point;
        Ok(())
    }
}

mod measurement {
    use super::corpus::{CASES, Case};
    use super::{HISTORICAL, REPETITIONS, WARMUP, Writer, statistic};
    use messages::normalize;
    use std::error::Error;
    use std::fs::OpenOptions;
    use std::io::{self, BufWriter, Write};
    use std::path::PathBuf;
    use std::time::Instant;

    #[derive(Clone, Copy)]
    struct Sample {
        ns: u64,
        bytes: usize,
        hash: u64,
    }

    struct Capture {
        first_entry: Sample,
        control: Vec<u64>,
        samples: Vec<(usize, usize, usize, Sample)>,
    }

    fn measure(use_case: &Case, output_writer: &mut Writer) -> io::Result<Sample> {
        output_writer.clean_up();
        let options = use_case.options();
        let startup_state = Instant::now();
        let outcome = normalize(
            std::hint::black_box(use_case.input_entry),
            std::hint::black_box(options),
            output_writer,
        );
        let output_result =
            std::hint::black_box(&output_writer.bytes[..output_writer.sequence_length]);
        let ns = u64::try_from(startup_state.elapsed().as_nanos()).map_err(io::Error::other)?;
        outcome.map_err(|_| {
            io::Error::other(if output_writer.surpassed {
                "normalizacion.salida_mayor_4096"
            } else {
                "normalizacion.error"
            })
        })?;
        if output_result != use_case.output_result.as_bytes() {
            return Err(io::Error::other(format!(
                "normalizacion.resultado_distinto: {}",
                use_case.object_name
            )));
        }
        Ok(Sample {
            ns,
            bytes: output_result.len(),
            hash: fnv1a64(output_result),
        })
    }

    fn fnv1a64(bytes: &[u8]) -> u64 {
        bytes
            .iter()
            .fold(14_695_981_039_346_656_037_u64, |hash, byte| {
                (hash ^ u64::from(*byte)).wrapping_mul(1_099_511_628_211)
            })
    }

    fn data_field(output_result: &mut impl Write, input_value: &str) -> io::Result<()> {
        output_result.write_all(b"\"")?;
        for byte in input_value.bytes() {
            output_result.write_all(if byte == b'"' {
                b"\"\""
            } else {
                std::slice::from_ref(&byte)
            })?;
        }
        output_result.write_all(b"\"")
    }

    fn call_arguments() -> Result<(PathBuf, &'static [Case]), Box<dyn Error>> {
        let mut args = std::env::args_os().skip(1);
        let file_path = PathBuf::from(args.next().ok_or("falta ruta csv")?);
        if !file_path.is_absolute() || file_path.extension().and_then(|e| e.to_str()) != Some("csv")
        {
            return Err("la ruta debe ser absoluta y terminar en .csv".into());
        }
        let cases = match args.next().as_deref() {
            None => &CASES[..HISTORICAL],
            Some(selection_option) if selection_option == "--ampliado" => &CASES[..],
            _ => return Err("se admite solo la opción --ampliado".into()),
        };
        if args.next().is_some() {
            return Err("sobran argumentos".into());
        }
        Ok((file_path, cases))
    }

    pub fn execute() -> Result<(), Box<dyn Error>> {
        let (file_path, cases) = call_arguments()?;
        let capture = capture_record(cases)?;
        save_csv(file_path, cases, &capture)?;
        inform(cases, &capture)?;
        Ok(())
    }

    fn order(quantity: usize, processing_round: usize) -> impl Iterator<Item = usize> {
        (0..quantity).map(move |item_position| {
            (item_position + quantity - processing_round % quantity) % quantity
        })
    }

    fn capture_record(cases: &[Case]) -> io::Result<Capture> {
        let mut output_writer = Writer::new_item();
        let first_entry = measure(&cases[0], &mut output_writer)?;
        for use_case in &cases[1..] {
            measure(use_case, &mut output_writer)?;
        }
        let control = measure_control()?;
        for processing_round in 0..WARMUP {
            for item_index in order(cases.len(), processing_round) {
                measure(&cases[item_index], &mut output_writer)?;
            }
        }
        Ok(Capture {
            first_entry,
            control,
            samples: measure_hot(cases, &mut output_writer)?,
        })
    }

    fn measure_control() -> io::Result<Vec<u64>> {
        let mut control = Vec::new();
        control
            .try_reserve_exact(REPETITIONS)
            .map_err(io::Error::other)?;
        for _ in 0..REPETITIONS {
            let startup_state = Instant::now();
            std::hint::black_box(());
            control
                .push(u64::try_from(startup_state.elapsed().as_nanos()).map_err(io::Error::other)?);
        }
        Ok(control)
    }

    fn measure_hot(
        cases: &[Case],
        output_writer: &mut Writer,
    ) -> io::Result<Vec<(usize, usize, usize, Sample)>> {
        let mut samples = Vec::new();
        samples
            .try_reserve_exact(REPETITIONS * cases.len())
            .map_err(io::Error::other)?;
        for processing_round in 0..REPETITIONS {
            for (item_position, item_index) in order(cases.len(), processing_round).enumerate() {
                let demonstration = measure(&cases[item_index], output_writer)?;
                samples.push((processing_round, item_position, item_index, demonstration));
            }
        }
        Ok(samples)
    }

    fn data_cases(csv: &mut impl Write, cases: &[Case]) -> io::Result<()> {
        for (item_index, use_case) in cases.iter().enumerate() {
            write_configuration(csv, item_index, use_case)?;
        }
        for (item_index, use_case) in cases.iter().enumerate() {
            write_result(csv, item_index, use_case)?;
        }
        Ok(())
    }

    fn write_configuration(
        csv: &mut impl Write,
        item_index: usize,
        use_case: &Case,
    ) -> io::Result<()> {
        write!(csv, "configuracion,,,{item_index},")?;
        data_field(csv, use_case.object_name)?;
        csv.write_all(b",")?;
        data_field(csv, use_case.input_entry)?;
        csv.write_all(b",")?;
        data_field(csv, use_case.describe_options())?;
        csv.write_all(b",,,\n")
    }

    fn write_result(csv: &mut impl Write, item_index: usize, use_case: &Case) -> io::Result<()> {
        write!(csv, "resultado,,,{item_index},,")?;
        data_field(csv, use_case.output_result)?;
        writeln!(
            csv,
            ",,,{},{}",
            use_case.output_result.len(),
            fnv1a64(use_case.output_result.as_bytes())
        )
    }

    fn save_csv(file_path: PathBuf, cases: &[Case], capture: &Capture) -> io::Result<()> {
        let file_item = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(file_path)?;
        let mut csv = BufWriter::new(file_item);
        writeln!(
            csv,
            "tipo,ronda,posicion,caso,nombre,entrada,opciones,ns,bytes,fnv1a64"
        )?;
        data_cases(&mut csv, cases)?;
        write_samples(&mut csv, capture)?;
        csv.flush()
    }

    fn write_samples(csv: &mut impl Write, capture: &Capture) -> io::Result<()> {
        let Capture {
            first_entry,
            control,
            samples,
        } = capture;
        writeln!(
            csv,
            "primera_proceso,,,0,simple,,,{},{},{}",
            first_entry.ns, first_entry.bytes, first_entry.hash
        )?;
        for (processing_round, ns) in control.iter().copied().enumerate() {
            writeln!(
                csv,
                "control_intervalo_vacio,{processing_round},{processing_round},,,,,{ns},0,0"
            )?;
        }
        for (processing_round, item_position, item_index, demonstration) in samples {
            writeln!(
                csv,
                "caliente,{processing_round},{item_position},{item_index},,,,{},{},{}",
                demonstration.ns, demonstration.bytes, demonstration.hash
            )?;
        }
        Ok(())
    }

    fn inform(cases: &[Case], capture: &Capture) -> io::Result<()> {
        let Capture {
            first_entry,
            control,
            samples,
        } = capture;
        let mut clock = control.clone();
        clock.sort_unstable();
        let p50_clock =
            statistic::percentile(&clock, 50).ok_or_else(|| io::Error::other("sin p50 reloj"))?;
        println!(
            "normalizacion primera_proceso_ns {} bytes {} fnv1a64 {} control_vacio_p50_ns {} muestras {} sin_restar",
            first_entry.ns,
            first_entry.bytes,
            first_entry.hash,
            p50_clock,
            control.len()
        );
        for (item_index, use_case) in cases.iter().enumerate() {
            let mut ns: Vec<_> = samples
                .iter()
                .filter(|(_, _, use_case, _)| *use_case == item_index)
                .map(|(_, _, _, m)| m.ns)
                .collect();
            ns.sort_unstable();
            let p50 = statistic::percentile(&ns, 50).ok_or_else(|| io::Error::other("sin p50"))?;
            let p95 = statistic::percentile(&ns, 95).ok_or_else(|| io::Error::other("sin p95"))?;
            let p99 = statistic::percentile(&ns, 99).ok_or_else(|| io::Error::other("sin p99"))?;
            println!(
                "normalizacion caso {} muestras {} p50_ns {} p95_ns {} p99_ns {} sin_latencia_de_lector",
                use_case.object_name,
                ns.len(),
                p50,
                p95,
                p99
            );
        }
        Ok(())
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    measurement::execute()
}

#[cfg(test)]
mod test_suite {
    use super::Writer;
    use std::fmt::Write;

    #[test]
    fn writer_rejects_overflow_without_overwriting_prefix() {
        let mut output_writer = Writer::new_item();
        let block_segment = "x".repeat(4096);
        assert!(output_writer.write_str(&block_segment).is_ok());
        assert_eq!(output_writer.sequence_length, 4096);
        assert!(output_writer.write_str("y").is_err());
        assert!(output_writer.surpassed);
        assert_eq!(output_writer.sequence_length, 4096);
        assert!(output_writer.bytes.iter().all(|byte| *byte == b'x'));
    }
}
