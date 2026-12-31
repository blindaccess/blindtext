//! The life of the worker: open the sessions, warm them, serve orders and fall back to the CPU.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::{Arc, OnceLock};
use std::thread::Thread;

use concurrency::{Consumer, CounterGeneration};
use ffi_espeak::{EngineEspeak, PreparationEspeak};
use ffi_onnxruntime::{EnvironmentOnnx, PolicyMemoryOrt, RuntimeOnnx, ThreadsSession};

use super::blocks::wake_consumer;
use super::hints::Hints;
use super::loading::{Load, load_data};
use super::pcm_settings::{self, Setting};
use super::publishing::publish_failure;
use super::{Session, StateThread, cache, cancellation, clips};
use crate::package_daniela::PackageDaniela;
use crate::piper::{
    AreaEncodingPiper, ConfigurationPiper, CostPiper, DecoderPiper, EncoderPiper, FactorSpeedPiper,
    PacePiper, warm_daniela,
};
use crate::piper_engine::control::Cancellers;
use crate::piper_engine::pcm::WriterPcm;
use crate::piper_engine::replacement::Replaced;
use crate::piper_engine::{
    AcceleratorDaniela, ErrorPiperEngine, IPA_MAX, MARGIN_SEGMENTS, ModeInput, ModelsDaniela,
    Order, PHONEMES_MAX, SEGMENT_CEILING,
};

/// How one set of sessions stopped serving orders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RunEnd {
    Closed,
    DeviceFailed,
}

/// Work that survives the change from an accelerator to the processor.
#[derive(Default)]
pub(super) struct Retry {
    accelerated: bool,
    order: Option<Order>,
}

impl Retry {
    // Serve the order kept from the failed device before the new ones.
    fn next_order(&mut self, orders: &mut Consumer<Order>) -> Option<Order> {
        self.order.take().or_else(|| match orders.receive() {
            concurrency::Reading::Element(order) => Some(order),
            _ => None,
        })
    }

    // Keep a wanted order that the device failed to finish. The phrase starts again, because
    // hearing its beginning twice is better than losing its end.
    fn keep(&mut self, order: &Order, error: Option<&ErrorPiperEngine>, is_wanted: bool) -> bool {
        let failed = self.accelerated
            && matches!(
                error,
                Some(ErrorPiperEngine::Model | ErrorPiperEngine::WithoutPcm)
            )
            && is_wanted;
        if failed {
            self.order = Some(*order);
        }
        failed
    }
}

/// Text areas that are reused for every phrase.
struct Workspace {
    cache: cache::Cache,
    ipa: String,
    clean: String,
    clause: String,
}

impl Workspace {
    fn new() -> Self {
        let area = || String::with_capacity(IPA_MAX);
        Self {
            cache: cache::Cache::new(),
            ipa: area(),
            clean: area(),
            clause: area(),
        }
    }

    // Synthesize a phrase; a phrase without audio counts as a failure.
    fn synthesize(
        &mut self,
        session: &mut Session<'_, '_>,
        order: &Order,
        current_status: &mut StateThread<'_>,
        bundle: Option<&PackageDaniela>,
    ) -> Option<ErrorPiperEngine> {
        let before = current_status.pcm.written_records();
        let outcome = self.cache.execute_processing(
            session,
            order,
            current_status,
            bundle,
            (&mut self.ipa, &mut self.clean, &mut self.clause),
        );
        let silent = !order.silent && current_status.pcm.written_records() == before;
        outcome
            .err()
            .or_else(|| silent.then_some(ErrorPiperEngine::WithoutPcm))
    }
}

/// Serves orders until the reader closes or the device fails.
fn manage(
    session: &mut Session<'_, '_>,
    (orders, mut hints): (&mut Consumer<Order>, Hints<'_>),
    current_status: &mut StateThread<'_>,
    bundle: Option<&PackageDaniela>,
    retry: &mut Retry,
) -> RunEnd {
    let mut workspace = Workspace::new();
    loop {
        let Some(order) = retry.next_order(orders) else {
            if current_status.closed_item.load(Ordering::Acquire) {
                return RunEnd::Closed;
            }
            if let Some(hint) = hints.latest(orders) {
                // A failed hint costs nothing: the real order reports its own failure.
                let _ = workspace.synthesize(
                    session,
                    &hint,
                    &mut current_status.with_generations(hints.generations),
                    None,
                );
                continue;
            }
            // `begin` and the shutdown wake this thread, so it never polls.
            std::thread::park();
            continue;
        };
        current_status.serving = order.id;
        if current_status.is_wanted(order.mark) {
            let error = workspace.synthesize(session, &order, current_status, bundle);
            // one that was cut or replaced meanwhile has no audio, and the device is not to blame
            let is_wanted = current_status.is_wanted(order.mark);
            if retry.keep(&order, error.as_ref(), is_wanted) {
                return RunEnd::DeviceFailed;
            }
            if let Some(error) = error {
                publish_failure(current_status, &order, error);
            }
        }
        current_status
            .processed_item
            .store(order.id, Ordering::Release);
        wake_consumer(current_status);
    }
}

/// Warms the voice with one syllable so the first phrase does not pay for the first inference. It
/// returns the decoder's area and how long the device takes.
pub(super) fn warm(
    serializer: &EncoderPiper<'_>,
    message_decoder: &DecoderPiper<'_>,
    ids: &mut [i64],
) -> Result<(Vec<f32>, CostPiper), ErrorPiperEngine> {
    let mut area = AreaEncodingPiper::new(ids);
    let buffer_capacity = message_decoder
        .capacity_area(SEGMENT_CEILING)
        .map_err(|_| ErrorPiperEngine::Model)?;
    let mut space = vec![0.0_f32; buffer_capacity];
    let cost = warm_daniela(serializer, message_decoder, &mut area, &mut space)
        .map_err(|_| ErrorPiperEngine::Model)?;
    Ok((space, cost))
}

/// What the thread receives at birth: the two rings and the shared flags.
pub(in crate::piper_engine) struct TradedValue {
    pub orders: Consumer<Order>,
    pub hint_orders: Consumer<Order>,
    pub pcm: WriterPcm,
    pub replaced: Arc<Replaced>,
    pub generations: Arc<CounterGeneration>,
    pub hints: Arc<CounterGeneration>,
    pub canceller: Arc<Cancellers>,
    pub processed_item: Arc<AtomicU64>,
    pub consumer: Arc<OnceLock<Thread>>,
    pub bundle: Option<std::path::PathBuf>,
    pub operation_mode: ModeInput,
    pub policy_memory: PolicyMemoryOrt,
}

impl TradedValue {
    fn manage(
        &mut self,
        session: &mut Session<'_, '_>,
        closed_item: &AtomicBool,
        bundle: Option<&PackageDaniela>,
        retry: &mut Retry,
    ) -> RunEnd {
        let mut current_status = StateThread {
            pcm: &mut self.pcm,
            generations: &self.generations,
            replaced: &self.replaced,
            serving: 0,
            processed_item: &self.processed_item,
            consumer: &self.consumer,
            closed_item,
        };
        manage(
            session,
            (
                &mut self.orders,
                Hints {
                    orders: &mut self.hint_orders,
                    generations: &self.hints,
                    waiting: None,
                },
            ),
            &mut current_status,
            bundle,
            retry,
        )
    }
}

/// What the worker receives once and keeps when it changes device.
struct Worker<'a> {
    models: &'a ModelsDaniela,
    closed_item: &'a AtomicBool,
    receive: &'a Receiver<PreparationEspeak>,
    notice: &'a SyncSender<Result<u32, ErrorPiperEngine>>,
    ready: bool,
    phonemizer: Option<EngineEspeak>,
    retry: Retry,
}

impl Worker<'_> {
    // Announce the voice and adopt eSpeak the first time that the sessions work.
    fn complete(&mut self, frequency: u32, mode: ModeInput) -> Result<(), ErrorPiperEngine> {
        if self.ready {
            return Ok(());
        }
        self.notice
            .send(Ok(frequency))
            .map_err(|_| ErrorPiperEngine::Model)?;
        self.ready = true;
        self.phonemizer = adopt_phonemizer(self.receive, mode)?;
        Ok(())
    }

    // Open the sessions on one device and serve orders until the reader closes or it fails.
    fn serve(
        &mut self,
        (json, model_encoder, model_decoder, runtime): &Load,
        accelerator: Option<&AcceleratorDaniela>,
        traded: &mut TradedValue,
    ) -> Result<RunEnd, ErrorPiperEngine> {
        let configuration =
            ConfigurationPiper::from_json(json).map_err(|_| ErrorPiperEngine::Model)?;
        let frequency = configuration.frequency_hz();
        let environment = open_environment(runtime, self.models, accelerator)?;
        let (serializer, message_decoder) = open_sessions(
            &environment,
            (model_encoder.bytes(), model_decoder.bytes()),
            &configuration,
            accelerator,
        )?;
        let mut area_phonemes = vec![0; PHONEMES_MAX];
        let mut ids = vec![0; PHONEMES_MAX];
        let (mut space_decoding, cost) = warm(&serializer, &message_decoder, &mut ids)?;
        let (speed, mut setting, pace) = prepare_settings(frequency, self.models, cost)?;
        let bundle = clips::load_data(traded.bundle.as_deref(), frequency);
        let monitor = cancellation::Monitor::new();
        let (orders, hints) = (Arc::clone(&traded.generations), Arc::clone(&traded.hints));
        let generations = cancellation::Generations {
            orders: &orders,
            hints: &hints,
        };
        std::thread::scope(|scope| {
            let _shutdown = cancellation::ShutdownEvent(&monitor);
            cancellation::launch(scope, &monitor, generations, &traded.canceller)
                .map_err(ErrorPiperEngine::Strand)?;
            self.complete(frequency, traded.operation_mode)?;
            let mut session = Session {
                cancellation: &monitor,
                engine: self.phonemizer.as_mut(),
                serializer: &serializer,
                message_decoder: &message_decoder,
                configuration: &configuration,
                area_phonemes: &mut area_phonemes,
                ids: &mut ids,
                space_decoding: &mut space_decoding,
                pace,
                speed,
                setting: setting.as_mut(),
            };
            let bundle = bundle.as_ref();
            Ok(traded.manage(&mut session, self.closed_item, bundle, &mut self.retry))
        })
    }
}

/// The worker: serves orders on the requested device and on the CPU after any device failure.
pub(in crate::piper_engine) fn labor(
    receive: &Receiver<PreparationEspeak>,
    models: &ModelsDaniela,
    mut traded: TradedValue,
    closed_item: &AtomicBool,
    notice: &SyncSender<Result<u32, ErrorPiperEngine>>,
) -> Result<(), ErrorPiperEngine> {
    let files = load_data(models, traded.policy_memory)?;
    let mut worker = Worker {
        models,
        closed_item,
        receive,
        notice,
        ready: false,
        phonemizer: None,
        retry: Retry::default(),
    };
    if let Some(accelerator) = &models.accelerator {
        worker.retry.accelerated = true;
        match worker.serve(&files, Some(accelerator), &mut traded) {
            Ok(RunEnd::Closed) => return Ok(()),
            // Once the voice is announced, only the phonemizer can fail here.
            Err(error) if worker.ready => return Err(error),
            Ok(RunEnd::DeviceFailed) | Err(_) => {}
        }
        worker.retry.accelerated = false;
        (accelerator.on_fallback)();
    }
    worker.serve(&files, None, &mut traded).map(|_| ())
}

// Prepare ONNX Runtime with the requested device.
fn open_environment<'runtime>(
    runtime: &'runtime RuntimeOnnx,
    models: &ModelsDaniela,
    accelerator: Option<&AcceleratorDaniela>,
) -> Result<EnvironmentOnnx<'runtime>, ErrorPiperEngine> {
    let mut environment = runtime
        .create_environment(models.threads())
        .map_err(|_| ErrorPiperEngine::Model)?;
    if let Some(accelerator) = accelerator {
        accelerator.apply(&mut environment, models.threads())?;
    }
    Ok(environment)
}

// Prepare the speed, the tone and a pace that waits for the audio that the tone holds.
fn prepare_settings(
    frequency: u32,
    models: &ModelsDaniela,
    cost: CostPiper,
) -> Result<(FactorSpeedPiper, Option<Setting>, PacePiper), ErrorPiperEngine> {
    let speed = FactorSpeedPiper::new(f32::from(models.speed.percentage()) / 100.0)
        .map_err(|_| ErrorPiperEngine::Model)?;
    let mut setting = pcm_settings::prepare(frequency, models.tone, models.duration)?;
    let held = pcm_settings::held_audio(setting.as_mut(), frequency)?;
    let pace = PacePiper::new(frequency, models.duration, SEGMENT_CEILING, cost);
    Ok((speed, setting, pace.with_held(held)))
}

/// The worker receives eSpeak only if it has to phonemize text.
fn adopt_phonemizer(
    receive: &Receiver<PreparationEspeak>,
    operation_mode: ModeInput,
) -> Result<Option<ffi_espeak::EngineEspeak>, ErrorPiperEngine> {
    if operation_mode == ModeInput::IpaAdapted {
        return Ok(None);
    }
    let preparation = receive.recv().map_err(|_| ErrorPiperEngine::Model)?;
    Ok(Some(preparation.adopt()))
}

/// Opens the encoder and the decoder on the accelerator, or on the processor without one.
fn open_sessions<'model>(
    environment: &'model EnvironmentOnnx<'_>,
    models: (&'model [u8], &'model [u8]),
    configuration: &'model ConfigurationPiper,
    accelerator: Option<&AcceleratorDaniela>,
) -> Result<(EncoderPiper<'model>, DecoderPiper<'model>), ErrorPiperEngine> {
    if let Some(accelerator) = accelerator {
        return accelerator.open(environment, models, configuration, MARGIN_SEGMENTS);
    }
    let threads = ThreadsSession::SharedItems;
    let encoder = EncoderPiper::prepare(environment, models.0, configuration, threads)
        .map_err(|_| ErrorPiperEngine::Model)?;
    let decoder = DecoderPiper::prepare_daniela(environment, models.1, threads, MARGIN_SEGMENTS)
        .map_err(|_| ErrorPiperEngine::Model)?;
    Ok((encoder, decoder))
}
