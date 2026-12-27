//! Piper startup and transfer of the exclusive eSpeak preparation.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle, Thread};
use std::time::Duration;

use concurrency::{CounterGeneration, create_ring};
use ffi_espeak::PreparationEspeak;
use ffi_onnxruntime::PolicyMemoryOrt;

use super::control::Cancellers;
use super::pcm::create_pcm;
use super::progress;
use super::replacement::Replaced;
use super::work::run::{TradedValue, labor};
use super::{COMMANDS, ErrorPiperEngine, ModeInput, ModelsDaniela, Piper, drop_hint};

impl Piper {
    /// Reserves the rings, creates the ONNX environment and launches the worker with the voice
    /// warmed up.
    ///
    /// `preparacion` is created at startup, before other threads, because of eSpeak's global state.
    ///
    /// # Errors
    /// The library or the voice is missing, or the environment, thread or warm-up could not be
    /// created.
    pub fn make(
        preparation: PreparationEspeak,
        models: ModelsDaniela,
    ) -> Result<Self, ErrorPiperEngine> {
        Self::create_with_backup(preparation, models).map_err(|(error, _)| error)
    }

    /// Creates the engine and returns eSpeak's original preparation if Piper's startup fails.
    ///
    /// # Errors
    /// The same as [`Self::crear`], along with the preparation not adopted for speaking with
    /// eSpeak.
    pub fn create_with_backup(
        preparation: PreparationEspeak,
        models: ModelsDaniela,
    ) -> Result<Self, (ErrorPiperEngine, Box<PreparationEspeak>)> {
        Self::create_with_backup_and_package(preparation, models, None)
    }

    /// Creates the engine with an optional package of precomputed clips.
    ///
    /// # Errors
    /// The same as [`Self::crear_con_respaldo`].
    pub fn create_with_backup_and_package(
        preparation: PreparationEspeak,
        models: ModelsDaniela,
        bundle: Option<PathBuf>,
    ) -> Result<Self, (ErrorPiperEngine, Box<PreparationEspeak>)> {
        Self::create_with_policy_and_package(preparation, models, bundle, PolicyMemoryOrt::Normal)
    }

    /// Creates the engine with the memory policy chosen for both models.
    ///
    /// # Errors
    /// Returns eSpeak's preparation if startup fails.
    pub fn create_with_policy_and_package(
        preparation: PreparationEspeak,
        models: ModelsDaniela,
        bundle: Option<PathBuf>,
        policy: PolicyMemoryOrt,
    ) -> Result<Self, (ErrorPiperEngine, Box<PreparationEspeak>)> {
        let (engine, deliver) = match Self::prepare(models, bundle, ModeInput::TextContent, policy)
        {
            Ok(prepared_item) => prepared_item,
            Err(error) => return Err((error, Box::new(preparation))),
        };
        deliver
            .send(preparation)
            .map_err(|error| (ErrorPiperEngine::Model, Box::new(error.0)))?;
        Ok(engine)
    }

    /// Creates the engine to receive adapted IPA without adopting eSpeak.
    ///
    /// # Errors
    /// The ONNX preparation, the rings or the thread fail.
    pub fn create_for_ipa(models: ModelsDaniela) -> Result<Self, ErrorPiperEngine> {
        Self::create_for_ipa_with_policy(models, PolicyMemoryOrt::Normal)
    }

    /// Creates the IPA engine with the memory policy chosen for both models.
    ///
    /// # Errors
    /// The ONNX preparation, the rings or the thread fail.
    pub fn create_for_ipa_with_policy(
        models: ModelsDaniela,
        policy: PolicyMemoryOrt,
    ) -> Result<Self, ErrorPiperEngine> {
        let (engine, deliver) = Self::prepare(models, None, ModeInput::IpaAdapted, policy)?;
        drop(deliver);
        Ok(engine)
    }

    fn prepare(
        models: ModelsDaniela,
        bundle: Option<PathBuf>,
        operation_mode: ModeInput,
        policy: PolicyMemoryOrt,
    ) -> Result<(Self, SyncSender<PreparationEspeak>), ErrorPiperEngine> {
        require_clauses()?;
        let (orders, commands_consumer) = create_ring(COMMANDS)?;
        let (hint_orders, hints) = create_ring(COMMANDS)?;
        let (pcm_producer, pcm) = create_pcm()?;
        let shared_value = Shared::new_item();
        let mark_audio = shared_value.generations.current_item();
        let traded = shared_value.traded_value(
            (commands_consumer, hints),
            (pcm_producer, Arc::clone(&pcm.replaced)),
            bundle,
            (operation_mode, policy),
        );
        let launch = fire(models, traded, Arc::clone(&shared_value.closed_item))?;
        let Shared {
            generations,
            hints,
            processed_item,
            closed_item,
            consumer,
            canceller,
        } = shared_value;
        let engine = Self {
            orders,
            hint_orders,
            operation_mode,
            pcm,
            generations,
            hints,
            canceller,
            processed_item,
            closed_item,
            consumer,
            mark_audio,
            last_entry: 0,
            last_mark: mark_audio,
            first_entry: 0,
            progress: progress::WorkerProgress::new(),
            threadlet: Some(launch.threadlet),
            lever: Some(launch.lever),
            frequency: launch.frequency,
        };
        Ok((engine, launch.deliver))
    }
}

/// Longest preparation of the models, the first time on a graphics card included.
const LONGEST_START: Duration = Duration::from_secs(60);

// Without the ends of the clauses every phrase would fail, and nobody would hear why.
fn require_clauses() -> Result<(), ErrorPiperEngine> {
    ffi_espeak::separates_clauses()
        .then_some(())
        .ok_or(ErrorPiperEngine::Espeak(
            ffi_espeak::ErrorEspeak::TerminatorNoAvailable,
        ))
}

struct Launch {
    lever: JoinHandle<()>,
    threadlet: Thread,
    frequency: u32,
    deliver: SyncSender<PreparationEspeak>,
}

/// Launches the worker and waits for the warm-up before transferring eSpeak's preparation.
fn fire(
    models: ModelsDaniela,
    traded: TradedValue,
    closed_item: Arc<AtomicBool>,
) -> Result<Launch, ErrorPiperEngine> {
    let (notice, wait_period) = sync_channel::<Result<u32, ErrorPiperEngine>>(1);
    let (deliver, receive) = sync_channel(0);
    let lever = thread::Builder::new()
        .name("hilo_piper".to_owned())
        .spawn(move || {
            let outcome = labor(&receive, &models, traded, &closed_item, &notice);
            if let Err(error) = outcome {
                let _ = notice.send(Err(error));
            }
        })
        .map_err(ErrorPiperEngine::Strand)?;
    match wait_period.recv_timeout(LONGEST_START) {
        Ok(Ok(frequency)) => {
            let threadlet = lever.thread().clone();
            Ok(Launch {
                lever,
                threadlet,
                frequency,
                deliver,
            })
        }
        Ok(Err(error)) => {
            let _ = lever.join();
            Err(error)
        }
        // The thread is stuck in a call to the device, so nobody waits for it.
        Err(RecvTimeoutError::Timeout) => Err(ErrorPiperEngine::Model),
        Err(RecvTimeoutError::Disconnected) => {
            let _ = lever.join();
            Err(ErrorPiperEngine::Model)
        }
    }
}

impl Drop for Piper {
    fn drop(&mut self) {
        self.closed_item.store(true, Ordering::Release);
        let mark = self.generations.current_item();
        let _ = self.generations.advance_from(mark);
        drop_hint(&self.hints, &self.canceller);
        if let Some(threadlet) = self.threadlet.take() {
            threadlet.unpark();
        }
        if let Some(lever) = self.lever.take() {
            progress::join_in_time(lever);
        }
    }
}

struct Shared {
    generations: Arc<CounterGeneration>,
    hints: Arc<CounterGeneration>,
    processed_item: Arc<AtomicU64>,
    closed_item: Arc<AtomicBool>,
    consumer: Arc<OnceLock<Thread>>,
    canceller: Arc<Cancellers>,
}

impl Shared {
    fn traded_value(
        &self,
        (orders, hint_orders): (
            concurrency::Consumer<super::Order>,
            concurrency::Consumer<super::Order>,
        ),
        (pcm, replaced): (super::pcm::WriterPcm, Arc<Replaced>),
        bundle: Option<PathBuf>,
        (operation_mode, policy_memory): (ModeInput, PolicyMemoryOrt),
    ) -> TradedValue {
        TradedValue {
            orders,
            hint_orders,
            pcm,
            replaced,
            generations: Arc::clone(&self.generations),
            hints: Arc::clone(&self.hints),
            canceller: Arc::clone(&self.canceller),
            processed_item: Arc::clone(&self.processed_item),
            consumer: Arc::clone(&self.consumer),
            bundle,
            operation_mode,
            policy_memory,
        }
    }

    fn new_item() -> Self {
        Self {
            generations: Arc::new(CounterGeneration::new_item()),
            hints: Arc::new(CounterGeneration::new_item()),
            processed_item: Arc::new(AtomicU64::new(0)),
            closed_item: Arc::new(AtomicBool::new(false)),
            consumer: Arc::new(OnceLock::new()),
            canceller: Arc::new(Cancellers::default()),
        }
    }
}
