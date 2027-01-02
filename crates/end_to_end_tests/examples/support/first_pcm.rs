use std::error::Error;
use std::io::{self, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use application_layer::{AudioOutput, SpeechEngine};
use domain::Priority;
use ffi_espeak::PreparationEspeak;
use ffi_pipewire::{ConfigurationOutput, LibraryPipewire, ProcessAudio, StateOutput, StreamOutput};
use infrastructure_audio::{ProcessorAudio, ProducerAudio, create_stream_audio};
use infrastructure_speech::{ConfigurationEspeak, Espeak, SettingEspeak};

const PHRASE: &str = "prueba de voz del lector de pantalla";
const WARMUP: u64 = 5;
const MEASUREMENTS: u64 = 20;
/// Longest wait for the first sound of a phrase, and for the next one while it sounds.
const TIMEOUT: Duration = Duration::from_secs(15);
const PAUSE: Duration = Duration::from_millis(1);
const SPEED_VARIABLE: &str = "BLINDTEXT_FIRST_PCM_SPEED";
const PHRASE_VARIABLE: &str = "BLINDTEXT_FIRST_PCM_PHRASE";

type Outcome<T> = Result<T, Box<dyn Error>>;

struct State {
    base: Instant,
    active: AtomicU64,
    first_sequence: AtomicU64,
    first_ns: AtomicU64,
    copied_items: AtomicU64,
    dropped_items: AtomicU64,
    callbacks: AtomicU64,
    quiet: AtomicU64,
    invalid_value: AtomicBool,
}

impl State {
    fn new() -> Self {
        Self {
            base: Instant::now(),
            active: AtomicU64::new(0),
            first_sequence: AtomicU64::new(0),
            first_ns: AtomicU64::new(0),
            copied_items: AtomicU64::new(0),
            dropped_items: AtomicU64::new(0),
            callbacks: AtomicU64::new(0),
            quiet: AtomicU64::new(0),
            invalid_value: AtomicBool::new(false),
        }
    }

    /// When the sequence in progress sounded for the first time.
    fn first_sound(&self) -> Option<Instant> {
        let active = self.active.load(Ordering::Acquire);
        let is_known = active > 0 && self.first_sequence.load(Ordering::Acquire) == active;
        is_known.then(|| self.base + Duration::from_nanos(self.first_ns.load(Ordering::Relaxed)))
    }

    fn now_ns(&self) -> Outcome<u64> {
        u64::try_from(self.base.elapsed().as_nanos())
            .map_err(|_| io::Error::other("reloj fuera de rango").into())
    }
}

struct Recipient {
    processor: ProcessorAudio<64>,
    current_status: Arc<State>,
}

impl ProcessAudio for Recipient {
    fn execute_processing(&mut self, output_result: &mut [f32]) {
        let summary = self.processor.execute_processing(output_result);
        let no_zero = output_result
            .iter()
            .any(|demonstration| *demonstration != 0.0);
        if output_result
            .iter()
            .any(|demonstration| !demonstration.is_finite())
            || summary.disconnected
        {
            self.current_status
                .invalid_value
                .store(true, Ordering::Release);
        }
        self.current_status
            .copied_items
            .fetch_add(summary.copied_items as u64, Ordering::Relaxed);
        self.current_status
            .dropped_items
            .fetch_add(summary.dropped_items as u64, Ordering::Relaxed);
        if no_zero {
            self.publish_first(summary.copied_items);
        }
        let callback = self.current_status.callbacks.fetch_add(1, Ordering::AcqRel) + 1;
        if !no_zero && summary.copied_items == 0 {
            self.current_status.quiet.store(callback, Ordering::Release);
        }
    }
}

impl Recipient {
    fn publish_first(&self, copied_items: usize) {
        let sequence_chain = self.current_status.active.load(Ordering::Acquire);
        if sequence_chain == 0 || copied_items == 0 {
            self.current_status
                .invalid_value
                .store(true, Ordering::Release);
            return;
        }
        if self.current_status.first_sequence.load(Ordering::Relaxed) == sequence_chain {
            return;
        }
        let Ok(ns) = u64::try_from(self.current_status.base.elapsed().as_nanos()) else {
            self.current_status
                .invalid_value
                .store(true, Ordering::Release);
            return;
        };
        self.current_status.first_ns.store(ns, Ordering::Relaxed);
        self.current_status
            .first_sequence
            .store(sequence_chain, Ordering::Release);
    }
}

/// The time that is left for something else to sound. Until the first sound it is the one since the order,
/// whatever silence is taken. Then it starts again with each sample, so a long phrase has all the time that it
/// needs.
struct Patience {
    taken: u64,
    limit: Instant,
    has_sounded: bool,
}

impl Patience {
    fn new(taken: u64, now: Instant) -> Self {
        Self {
            taken,
            limit: now + TIMEOUT,
            has_sounded: false,
        }
    }

    /// `first` is when the first sound came, if it did, however late anybody looks.
    fn is_over(&mut self, taken: u64, first: Option<Instant>, now: Instant) -> bool {
        if !self.has_sounded
            && let Some(first) = first
        {
            if first >= self.limit {
                return true;
            }
            *self = Self {
                has_sounded: true,
                ..Self::new(taken, now)
            };
        } else if self.has_sounded && taken != self.taken {
            self.limit = now + TIMEOUT;
        }
        self.taken = taken;
        now >= self.limit
    }
}

struct Count {
    synthesized: u64,
    accepted_items: u64,
}

struct Record {
    sequence_chain: u64,
    startup_state: u64,
    base_copied: u64,
    base_discarded: u64,
    item_count: Count,
}

struct Meter {
    phrase: String,
    engine: Espeak,
    producer: ProducerAudio<64>,
    audio_stream: StreamOutput<Recipient>,
    current_status: Arc<State>,
    frequency: u32,
}

pub(crate) fn execute() -> Outcome<()> {
    let mut meter = prepare()?;
    let outcome = meter.execute_batch();
    let close_out = meter.audio_stream.shut();
    if let Err(error) = outcome {
        if let Err(error_shutdown) = close_out {
            eprintln!("También falló el cierre del flujo: {error_shutdown}");
        }
        return Err(error);
    }
    close_out?;
    eprintln!(
        "Completados un pedido inicial, cuatro de calentamiento y {MEASUREMENTS} mediciones."
    );
    Ok(())
}

fn prepare_espeak_measured() -> Outcome<PreparationEspeak> {
    let startup_state = Instant::now();
    let preparation = PreparationEspeak::new()?;
    let duration_ns = u64::try_from(startup_state.elapsed().as_nanos())
        .map_err(|_| io::Error::other("duración de preparación fuera de rango"))?;
    eprintln!("BT_PREPARACION_NS={duration_ns}");
    Ok(preparation)
}

// Starts eSpeak and queues the speech rate from the environment, in words per minute.
fn mount_engine(preparation: PreparationEspeak) -> Outcome<Espeak> {
    let mut engine = Espeak::make(preparation, ConfigurationEspeak::default())?;
    let Ok(text) = std::env::var(SPEED_VARIABLE) else {
        return Ok(engine);
    };
    let speed: i32 = text.parse()?;
    engine.adjust(SettingEspeak::speed(speed)?)?;
    eprintln!("BT_VELOCIDAD={speed}");
    Ok(engine)
}

fn prepare() -> Outcome<Meter> {
    let preparation = prepare_espeak_measured()?;
    let engine = mount_engine(preparation)?;
    let frequency = engine.frequency();
    if frequency == 0 {
        return Err(io::Error::other("frecuencia de voz inválida").into());
    }
    let library = LibraryPipewire::load_data()?;
    let (control, mut producer, processor) = create_stream_audio::<64>(128)?;
    let mark = control
        .current()
        .ok_or_else(|| io::Error::other("marca ausente"))?;
    producer.prepare_generation(&mark)?;
    let current_status = Arc::new(State::new());
    let receiver = Recipient {
        processor,
        current_status: Arc::clone(&current_status),
    };
    let configuration = ConfigurationOutput::new(frequency, 128, 4096)?;
    let audio_stream = StreamOutput::new(&library, configuration, receiver)?;
    let phrase = std::env::var(PHRASE_VARIABLE).unwrap_or_else(|_| PHRASE.to_owned());
    Ok(Meter {
        phrase,
        engine,
        producer,
        audio_stream,
        current_status,
        frequency,
    })
}

impl Meter {
    fn execute_batch(&mut self) -> Outcome<()> {
        wait_link()?;
        let callback_prior = self.current_status.callbacks.load(Ordering::Acquire);
        self.wait_silence(callback_prior, &mut Patience::new(0, Instant::now()))?;
        println!(
            "secuencia,fase,inicio_ns,primer_pcm_ns,delta_ns,frecuencia_hz,sintetizadas,aceptadas,copiadas"
        );
        for sequence_chain in 1..=WARMUP + MEASUREMENTS {
            self.measure(sequence_chain)?;
        }
        Ok(())
    }

    fn measure(&mut self, sequence_chain: u64) -> Outcome<()> {
        let base_copied = self.current_status.copied_items.load(Ordering::Acquire);
        let base_discarded = self.current_status.dropped_items.load(Ordering::Acquire);
        self.current_status
            .active
            .store(sequence_chain, Ordering::Release);
        let patience = &mut Patience::new(base_copied, Instant::now());
        let startup_state = self.current_status.now_ns()?;
        self.engine.launch(&self.phrase, Priority::Removal)?;
        let item_count = self.feed_input(patience)?;
        self.wait_consumption(base_copied, item_count.accepted_items, patience)?;
        let callback = self.current_status.callbacks.load(Ordering::Acquire);
        self.wait_silence(callback, patience)?;
        self.current_status.active.store(0, Ordering::Release);
        self.validate_value(Record {
            sequence_chain,
            startup_state,
            base_copied,
            base_discarded,
            item_count,
        })?;
        Ok(())
    }

    fn feed_input(&mut self, patience: &mut Patience) -> Outcome<Count> {
        let mut pcm = [0.0_f32; 512];
        let mut synthesized = 0_u64;
        let mut accepted_items = 0_u64;
        loop {
            self.inspect_state(patience)?;
            let audio_chunk = self.engine.synthesize(&mut pcm)?;
            if audio_chunk.samples > pcm.len() {
                return Err(io::Error::other("trozo inválido").into());
            }
            synthesized += audio_chunk.samples as u64;
            accepted_items += self.write_chunk(&pcm[..audio_chunk.samples], patience)?;
            if audio_chunk.completed_record {
                return Ok(Count {
                    synthesized,
                    accepted_items,
                });
            }
            if audio_chunk.samples == 0 {
                thread::sleep(PAUSE);
            }
        }
    }

    fn write_chunk(&mut self, pcm: &[f32], patience: &mut Patience) -> Outcome<u64> {
        let mut item_position = 0;
        let mut accepted_items = 0_u64;
        while item_position < pcm.len() {
            self.inspect_state(patience)?;
            let quantity = self.producer.author(&pcm[item_position..pcm.len()])?;
            if quantity > pcm.len() - item_position {
                return Err(io::Error::other("aceptación inválida").into());
            }
            item_position += quantity;
            accepted_items += quantity as u64;
            if quantity == 0 {
                thread::sleep(PAUSE);
            }
        }
        Ok(accepted_items)
    }

    fn wait_consumption(
        &self,
        base: u64,
        accepted_items: u64,
        patience: &mut Patience,
    ) -> Outcome<()> {
        loop {
            self.inspect_state(patience)?;
            let copied_items = self.current_status.copied_items.load(Ordering::Acquire) - base;
            if copied_items == accepted_items && accepted_items > 0 {
                return Ok(());
            }
            if copied_items > accepted_items {
                return Err(io::Error::other("consumo inesperado").into());
            }
            thread::sleep(PAUSE);
        }
    }

    fn wait_silence(&self, after: u64, patience: &mut Patience) -> Outcome<()> {
        loop {
            self.inspect_state(patience)?;
            if self.current_status.quiet.load(Ordering::Acquire) > after {
                return Ok(());
            }
            thread::sleep(PAUSE);
        }
    }

    fn inspect_state(&self, patience: &mut Patience) -> Outcome<()> {
        let taken = self.current_status.copied_items.load(Ordering::Acquire);
        if patience.is_over(taken, self.current_status.first_sound(), Instant::now()) {
            return Err(io::Error::other("plazo vencido").into());
        }
        if self.current_status.invalid_value.load(Ordering::Acquire)
            || matches!(
                self.audio_stream.current_status(),
                StateOutput::Error | StateOutput::ClosedItem
            )
            || self.audio_stream.cause_failure().is_some()
        {
            return Err(io::Error::other("flujo o medición inválidos").into());
        }
        Ok(())
    }

    fn validate_value(&self, registration: Record) -> Outcome<()> {
        let Record {
            sequence_chain,
            startup_state,
            base_copied: base,
            base_discarded: dropped_items,
            item_count,
        } = registration;
        let Count {
            synthesized,
            accepted_items,
        } = item_count;
        self.inspect_state(&mut Patience::new(0, Instant::now()))?;
        let first_entry = self.current_status.first_sequence.load(Ordering::Acquire);
        let first_ns = self.current_status.first_ns.load(Ordering::Relaxed);
        let copied_items = self.current_status.copied_items.load(Ordering::Acquire) - base;
        if first_entry != sequence_chain
            || first_ns < startup_state
            || synthesized == 0
            || synthesized != accepted_items
            || accepted_items != copied_items
            || self.current_status.dropped_items.load(Ordering::Acquire) != dropped_items
        {
            return Err(io::Error::other("medición incompleta o audio obsoleto").into());
        }
        let phase = if sequence_chain == 1 {
            "inicial"
        } else if sequence_chain <= WARMUP {
            "calentamiento"
        } else {
            "medicion"
        };
        println!(
            "{sequence_chain},{phase},{startup_state},{first_ns},{},{},{synthesized},{accepted_items},{copied_items}",
            first_ns - startup_state,
            self.frequency
        );
        Ok(())
    }
}

fn wait_link() -> Outcome<()> {
    // The controller confirms the graph before starting the measurement window.
    eprintln!("preparado primer_pcm");
    let mut order = [0_u8; 9];
    io::stdin().read_exact(&mut order)?;
    if &order != b"enlazado\n" {
        return Err(io::Error::other("confirmación de enlace inválida").into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "first_pcm/test_suite.rs"]
mod test_suite;
