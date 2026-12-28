//! Measures what Daniela gains and spends when she prepares the next line in advance.
//!
//! Usage: `anticipation_benchmark library voice_folder gap_ms`. It walks down a page, goes back
//! one line every eight, and reads the audio in real time. Each row is one line.

#[cfg(target_os = "linux")]
mod linux {
    use std::error::Error;
    use std::path::{Path, PathBuf};
    use std::thread;
    use std::time::{Duration, Instant};

    use application_layer::SpeechEngine;
    use domain::Priority;
    use ffi_espeak::PreparationEspeak;
    use infrastructure_speech::engine_reader::{EngineReader, anticipate};
    use infrastructure_speech::{ModelsDaniela, PartsModel, Piper};

    const LINES: [&str; 12] = [
        "El municipio abrió la inscripción para los talleres de verano.",
        "Las clases empiezan el primer lunes de enero.",
        "enlace Ver todos los talleres",
        "título nivel 2 Requisitos",
        "Hay que presentar el documento y un comprobante de domicilio.",
        "Los menores de edad necesitan la autorización de una persona adulta.",
        "enlace Descargar la autorización en PDF",
        "título nivel 2 Horarios",
        "La oficina atiende de lunes a viernes, de ocho a catorce horas.",
        "También se puede hacer el trámite por internet, sin sacar turno.",
        "botón Iniciar el trámite",
        "Si tenés dudas, escribí a la mesa de entradas o llamá por teléfono.",
    ];
    const STEPS: usize = 36;
    const TICK: Duration = Duration::from_millis(2);

    /// The line of each step: down, with one step back every eight.
    fn route() -> Vec<(usize, isize)> {
        let mut line = 0_isize;
        (0..STEPS)
            .map(|step| {
                let direction = if step % 8 == 7 { -1 } else { 1 };
                line += direction;
                (index(line), direction)
            })
            .collect()
    }

    fn index(line: isize) -> usize {
        line.rem_euclid(LINES.len().cast_signed()).cast_unsigned()
    }

    /// CPU time of this process, from the scheduler ticks of `/proc`.
    fn cpu_ms() -> Result<u64, Box<dyn Error>> {
        let stat = std::fs::read_to_string("/proc/self/stat")?;
        Ok(ticks_of(&stat)? * 10)
    }

    /// Speaks a line until the gap ends and returns the time to its first audio.
    fn listen(
        engine: &mut EngineReader,
        text: &str,
        next: Option<&str>,
        gap: Duration,
    ) -> Result<Option<Duration>, Box<dyn Error>> {
        let mut samples = vec![0.0_f32; (engine.frequency() / 500) as usize];
        let start = Instant::now();
        engine.launch(text, Priority::Interrupt)?;
        if let Some(next) = next {
            anticipate(engine, next);
        }
        let mut first = None;
        while start.elapsed() < gap {
            let chunk = engine.synthesize(&mut samples)?;
            if chunk.samples > 0 {
                first.get_or_insert_with(|| start.elapsed());
                thread::sleep(TICK);
            } else {
                thread::sleep(TICK / 20);
            }
        }
        Ok(first)
    }

    /// Daniela's files in the installed layout.
    fn models(library: PathBuf, voice: &Path) -> ModelsDaniela {
        let name = "es_AR-daniela-high";
        ModelsDaniela {
            library,
            json: voice.join(format!("{name}.onnx.json")).into(),
            parts: PartsModel::Split {
                encoder: voice.join(format!("transmision/{name}.encoder.onnx")),
                decoder: voice.join(format!("transmision/{name}.decoder.onnx")),
            },
            threads: 2,
            tone: domain::DanielaPitch::default(),
            speed: domain::DanielaSpeed::default(),
            duration: domain::DanielaDuration::default(),
            accelerator: None,
        }
    }

    /// The user and system ticks. Both have to be there, because zero is also a measurement.
    fn ticks_of(stat: &str) -> Result<u64, Box<dyn Error>> {
        let fields = stat.rsplit_once(')').ok_or("stat without a name")?.1;
        let mut fields = fields.split_whitespace().skip(11);
        let mut next = || Ok::<u64, Box<dyn Error>>(fields.next().ok_or("stat is cut")?.parse()?);
        Ok(next()? + next()?)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_cut_reading_is_not_a_measurement() {
            let stat = |ticks: &str| format!("7 (a) b) S{}{ticks}", " 1".repeat(10));
            assert_eq!(ticks_of(&stat(" 0 0 9")).unwrap(), 0);
            assert_eq!(ticks_of(&stat(" 3 4 9")).unwrap(), 7);
            for cut in ["", " 3", " 3 x"] {
                assert!(ticks_of(&stat(cut)).is_err());
            }
        }
    }

    /// Walks the route once and prints a row for each line.
    fn walk(
        engine: &mut EngineReader,
        anticipated: bool,
        gap: Duration,
    ) -> Result<(), Box<dyn Error>> {
        for (step, (line, direction)) in route().into_iter().enumerate() {
            let before = cpu_ms()?;
            let following = LINES[index(line.cast_signed() + direction)];
            let first = listen(engine, LINES[line], anticipated.then_some(following), gap)?
                .ok_or_else(|| format!("step {step}: no audio in {} ms", gap.as_millis()))?;
            println!(
                "{anticipated},{step},{line},{},{}",
                first.as_micros(),
                cpu_ms()? - before
            );
        }
        Ok(())
    }

    pub fn main() -> Result<(), Box<dyn Error>> {
        let mut arguments = std::env::args().skip(1);
        let mut next = || arguments.next().ok_or("library voice_folder gap_ms");
        let library = PathBuf::from(next()?);
        let voice = PathBuf::from(next()?);
        let gap = Duration::from_millis(next()?.parse::<std::num::NonZeroU32>()?.get().into());
        let piper = Piper::make(PreparationEspeak::new_instance()?, models(library, &voice))?;
        let mut engine = EngineReader::Daniela(piper);
        println!("anticipated,step,line,first_pcm_us,cpu_ms");
        for anticipated in [false, true, false, true] {
            walk(&mut engine, anticipated, gap)?;
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::main()
}

#[cfg(not(target_os = "linux"))]
fn main() -> std::process::ExitCode {
    eprintln!("this benchmark needs Linux");
    std::process::ExitCode::from(2)
}
