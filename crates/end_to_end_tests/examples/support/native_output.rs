//! Pieces shared by the probes of the native output.
#![allow(dead_code)] // each probe uses only some of them.

use crate::callback_measurement::ResultMeasurement;
use application_layer::AudioOutput;
use ffi_pipewire::{
    ConfigurationOutput, FailureOutput, LibraryPipewire, ProcessAudio, StateOutput, StreamOutput,
};
use infrastructure_audio::{ControlAudio, ProcessorAudio, ProducerAudio, create_stream_audio};
use std::error::Error;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

pub type Outcome<T = ()> = Result<T, Box<dyn Error>>;

pub fn failure(code: &'static str) -> io::Error {
    io::Error::other(code)
}

/// Fails with the code unless the condition holds.
pub fn require(holds: bool, code: &'static str) -> Result<(), io::Error> {
    if holds { Ok(()) } else { Err(failure(code)) }
}

/// Tells something to the script that drives the probe.
pub fn say(line: &str) -> Result<(), io::Error> {
    println!("{line}");
    io::stdout().flush()
}

/// The folder of the private session of audio.
pub fn private_runtime() -> Outcome<PathBuf> {
    let runtime = PathBuf::from(std::env::var("XDG_RUNTIME_DIR")?);
    let is_private = runtime
        .parent()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with("blindtext-sesion-audio."));
    let is_runtime = runtime.is_absolute() && runtime.is_dir() && runtime.ends_with("runtime");
    require(is_private && is_runtime, "audio.runtime_no_privado")?;
    Ok(runtime)
}

/// A file with which the script allows a step; it cannot exist yet.
pub fn new_gate(runtime: &Path, name: &str) -> Result<PathBuf, io::Error> {
    let gate = runtime.join(name);
    require(!gate.exists(), "audio.gate_preexistente")?;
    Ok(gate)
}

/// The gate that says that the stream of the cycle is linked.
pub fn link_gate(cycle: u8) -> Outcome<PathBuf> {
    let runtime = private_runtime()?;
    Ok(new_gate(&runtime, &format!("salida-enlazada-{cycle}"))?)
}

/// Repeats an attempt until it gives something, or fails with the code when the time is over.
pub fn until<T>(
    limit: Instant,
    pause: Duration,
    code: &'static str,
    mut attempt: impl FnMut() -> Outcome<Option<T>>,
) -> Outcome<T> {
    loop {
        if let Some(done) = attempt()? {
            return Ok(done);
        }
        require(Instant::now() < limit, code)?;
        thread::sleep(pause);
    }
}

/// What a callback tells of its own life.
#[derive(Default)]
pub struct Life {
    callbacks: AtomicU64,
    destroyed: AtomicU64,
    destroyed_elsewhere: AtomicBool,
    pub measurement: ResultMeasurement,
}

impl Life {
    pub fn note_callback(&self) {
        self.callbacks.fetch_add(1, Ordering::Release);
    }

    pub fn callbacks(&self) -> u64 {
        self.callbacks.load(Ordering::Acquire)
    }

    /// Called by the destructor of the processor, which belongs to the control thread.
    pub fn note_drop(&self, control: ThreadId) {
        let elsewhere = thread::current().id() != control;
        self.destroyed_elsewhere.store(elsewhere, Ordering::Release);
        self.destroyed.fetch_add(1, Ordering::Release);
    }

    pub fn is_measured(&self) -> bool {
        self.measurement
            .measurement_finished
            .load(Ordering::Acquire)
    }

    /// The processor was destroyed once by the control thread, and its callbacks were measured.
    fn check_end(&self) -> Result<(), io::Error> {
        let destroyed_here = self.destroyed.load(Ordering::Acquire) == 1
            && !self.destroyed_elsewhere.load(Ordering::Acquire);
        require(destroyed_here, "audio.cierre_fuera_del_control")?;
        let failed = self.measurement.error_measurement.load(Ordering::Acquire);
        require(!failed && self.is_measured(), "audio.medicion_invalida")
    }

    /// What the measured callbacks reserved, once the output ended well: something only if they
    /// did it on purpose.
    pub fn reservations(&self, positive: bool) -> Result<usize, io::Error> {
        self.check_end()?;
        let reservations = self.measurement.reservations_rust.load(Ordering::Acquire);
        require(
            (reservations > 0) == positive,
            "audio.reservas_rust_inesperadas",
        )?;
        Ok(reservations)
    }
}

/// The samples a callback gave, in memory reserved before the first one.
pub struct Trace {
    samples: Box<[AtomicU32]>,
    cursor: AtomicUsize,
}

impl Trace {
    pub fn new(capacity: usize) -> Self {
        Self {
            samples: (0..capacity).map(|_| AtomicU32::new(0)).collect(),
            cursor: AtomicUsize::new(0),
        }
    }

    pub fn len(&self) -> usize {
        self.cursor.load(Ordering::Acquire)
    }

    /// Called by the callback; false when there is no room.
    pub fn write(&self, block: &[f32]) -> bool {
        let start = self.cursor.load(Ordering::Relaxed);
        let end = start.saturating_add(block.len());
        let Some(room) = self.samples.get(start..end) else {
            return false;
        };
        for (slot, sample) in room.iter().zip(block) {
            slot.store(sample.to_bits(), Ordering::Relaxed);
        }
        self.cursor.store(end, Ordering::Release);
        true
    }

    pub fn samples(&self) -> Vec<f32> {
        self.samples[..self.len()]
            .iter()
            .map(|sample| f32::from_bits(sample.load(Ordering::Acquire)))
            .collect()
    }
}

/// The control and the producer of one source.
pub struct Source<const N: usize> {
    pub control: ControlAudio,
    pub producer: ProducerAudio<N>,
}

impl<const N: usize> Source<N> {
    /// Writes samples that must fit whole, in the current generation.
    pub fn fill(&mut self, samples: &[f32]) -> Outcome {
        let mark = self
            .control
            .current()
            .ok_or_else(|| failure("audio.marca_ausente"))?;
        self.producer.prepare_generation(&mark)?;
        let written = self.producer.author(samples)?;
        Ok(require(
            written == samples.len(),
            "audio.muestras_incompletas",
        )?)
    }
}

/// A source of so many blocks with its first samples, and who takes them.
pub fn open_source<const N: usize>(
    blocks: usize,
    samples: &[f32],
) -> Outcome<(Source<N>, ProcessorAudio<N>)> {
    let (control, producer, processor) = create_stream_audio::<N>(blocks)?;
    let mut source = Source { control, producer };
    source.fill(samples)?;
    Ok((source, processor))
}

/// Opens the stream and tells the script that it can link it.
pub fn open_output<P: ProcessAudio>(
    library: LibraryPipewire,
    config: ConfigurationOutput,
    processor: P,
    cycle: u8,
) -> Outcome<StreamOutput<P>> {
    let stream = StreamOutput::new(&library, config, processor)?;
    let process = std::process::id();
    say(&format!("salida preparada pid {process} ciclo {cycle}"))?;
    Ok(stream)
}

pub fn check_running<P: ProcessAudio>(stream: &StreamOutput<P>) -> Result<(), io::Error> {
    let stopped = matches!(
        stream.current_status(),
        StateOutput::Error | StateOutput::ClosedItem
    );
    require(!stopped, "audio.flujo_detenido")
}

/// How much the stream did until it was closed.
#[derive(Clone, Copy)]
pub struct Closed {
    pub callbacks: u64,
    pub processed: u64,
}

impl Closed {
    /// The last lines of a cycle, once its callbacks are checked.
    pub fn finish(self, cycle: u8, life: &Life, samples: &AtomicU64) -> Result<(), io::Error> {
        tell_reservations(cycle, life.reservations(cycle == 1)?);
        self.tell(cycle, samples.load(Ordering::Acquire))
    }

    pub fn tell(self, cycle: u8, samples: u64) -> Result<(), io::Error> {
        let Self {
            callbacks,
            processed,
        } = self;
        say(&format!(
            "salida cerrada ciclo {cycle} callbacks {callbacks} procesadas {processed} muestras {samples}"
        ))
    }
}

/// What the end of a phrase needs of its output.
pub trait Given {
    /// Buffers that the server took.
    fn given(&self) -> u64;
    fn close(&mut self) -> Outcome;
    fn cause(&self) -> Option<FailureOutput>;
}

impl<P: ProcessAudio> Given for StreamOutput<P> {
    fn given(&self) -> u64 {
        self.provided()
    }

    fn close(&mut self) -> Outcome {
        Ok(self.shut()?)
    }

    fn cause(&self) -> Option<FailureOutput> {
        self.cause_failure()
    }
}

/// Waits for another buffer: the last copy only counts as given when its buffer is.
pub fn wait_last_given(
    output: &impl Given,
    wait: impl FnOnce(&mut dyn FnMut() -> Outcome<Option<()>>) -> Outcome,
) -> Outcome {
    let before = output.given();
    wait(&mut || Ok((output.given() > before).then_some(())))
}

/// Closes an output twice, with a check after it, and then looks at why it failed.
pub fn close_checked(output: &mut impl Given, check: impl FnOnce() -> Outcome) -> Outcome {
    output.close()?;
    output.close()?;
    check()?;
    Ok(check_cause(output.cause())?)
}

/// A stream can close well after it failed to give its last buffer.
pub fn check_cause(cause: Option<FailureOutput>) -> Result<(), io::Error> {
    cause.map_or(Ok(()), |cause| {
        Err(io::Error::other(format!("audio.entrega_fallida {cause:?}")))
    })
}

/// Closes a stream that is still running, twice. No callback comes after it, and none failed.
pub fn close_output<P: ProcessAudio>(mut stream: StreamOutput<P>, life: &Life) -> Outcome<Closed> {
    check_running(&stream)?;
    let processed = stream.processed_items();
    require(processed > 0, "audio.sin_callbacks_procesados")?;
    let mut callbacks = 0;
    close_checked(&mut stream, || {
        callbacks = life.callbacks();
        thread::sleep(Duration::from_millis(20));
        let is_over = life.callbacks() == callbacks;
        Ok(require(is_over, "audio.callback_despues_del_cierre")?)
    })?;
    Ok(Closed {
        callbacks,
        processed,
    })
}

/// Runs both cycles of a probe; the first one reserves on purpose, to prove the measurement.
pub fn run_cycles(mut check_cycle: impl FnMut(LibraryPipewire, u8) -> Outcome) -> Outcome {
    let library = LibraryPipewire::load_data()?;
    for cycle in 1..=2 {
        check_cycle(library, cycle)?;
    }
    println!("salida nula comprobada ciclos 2; reservas rust medidas, sin latencia ni malloc c");
    Ok(())
}

pub fn tell_reservations(cycle: u8, reservations: usize) {
    println!("reservas ciclo {cycle} rust {reservations} callbacks_completos 2");
}

/// Writes the trace where the script asks, one sample per line.
pub fn save_trace(variable: &str, cycle: u8, samples: &[f32]) -> Outcome {
    let Some(prefix) = std::env::var_os(variable) else {
        return Ok(());
    };
    let path = PathBuf::from(format!("{}-{cycle}.hex", Path::new(&prefix).display()));
    require(path.is_absolute(), "audio.ruta_traza_no_absoluta")?;
    let mut file = io::BufWriter::new(std::fs::File::create_new(path)?);
    for sample in samples {
        writeln!(file, "{:08x}", sample.to_bits())?;
    }
    Ok(file.flush()?)
}
