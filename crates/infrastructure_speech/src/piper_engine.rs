//! Piper voice engine (Daniela High) with the same interface as `Espeak`.
//!
//! The text arrives through a fixed-size order ring, and the worker phonemizes it with eSpeak,
//! encodes it and decodes it in chunks on its own thread. The PCM leaves through an internal ring
//! larger than two chunks, so `MotorVoz::sintetizar` only copies: it does not allocate, wait or
//! block. The cut advances the generation and validity stops decoding at the next chunk; a new cut
//! does not wait for the inference in progress.
//!
//! In text mode, eSpeak belongs to the worker: the worker is the only one that calls it, and it
//! uses it only to phonemize, never to speak. In IPA mode the caller keeps eSpeak.
//!
//! Inference threads default to two: with all cores, on a machine with two effective cores the
//! audio thread is left without a turn and the sound cuts out (measured 2026-11-23). Creating and
//! destroying belong to startup, outside the real-time path.

mod accelerator;
mod admission;
mod control;
mod models;
mod pcm;
mod progress;
mod replacement;
mod startup_layer;
#[cfg(test)]
mod test_activity;
mod tone_pcm;
mod work;
pub use accelerator::{AcceleratorDaniela, OpenVinoDevice};
pub use control::ControlPiper;
use control::{Cancellers, drop_hint};
pub use models::{CardVoice, ModelsDaniela, PartsModel, can_shorten_daniela};
pub use tone_pcm::ErrorTone;

use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{JoinHandle, Thread};
use std::time::{Duration, Instant};

use application_layer::{ChunkSpeech, SpeechEngine};
use concurrency::{CounterGeneration, ErrorCreationRing, MarkGeneration, Producer};
use domain::{KeyClipCharacter, Priority};
pub use ffi_onnxruntime::PolicyMemoryOrt;
use ffi_onnxruntime::{ErrorMappingOrt, ErrorOnnx};
use thiserror::Error;

use crate::phonemes::{CAPACITY_PHONEMES, LIMIT_TEXT};
use pcm::ReaderPcm;

/// eSpeak phoneme bytes and identifiers of a phrase.
pub(super) const PHONEMES_MAX: usize = 16_384;
/// The longest segment that the decoder receives, in frames: a second and a half of voice.
pub(super) const SEGMENT_CEILING: NonZeroUsize = NonZeroUsize::MIN.saturating_add(127);
/// Pending orders between the loop and the worker.
const COMMANDS: usize = 4;
/// Bytes of the text of an order, without the NUL: the same as eSpeak.
const TEXT_MAX: usize = LIMIT_TEXT;
/// Bytes of the adapted phonemes of an order, more than ten minutes of voice.
pub(super) const IPA_MAX: usize = CAPACITY_PHONEMES;
/// Frames at each side of a segment that the decoder needs to give the same audio.
const MARGIN_SEGMENTS: usize = 13;
/// Default inference threads: never all cores, or the audio is left without a turn.
pub const THREADS_PER_OMISSION: u8 = 2;
/// Worker's wait when the PCM ring is full.
pub(super) const RETRY: Duration = Duration::from_millis(1);

/// Why the Daniela engine could not be created or used.
#[derive(Debug, Error)]
pub enum ErrorPiperEngine {
    #[error("piper_motor.anillo")]
    Ring(#[from] ErrorCreationRing),
    #[error("piper_motor.hilo")]
    Strand(#[source] std::io::Error),
    #[error("piper_motor.modelo")]
    Model,
    #[error("piper_motor.grafo: {0}")]
    Graph(#[source] crate::piper::ErrorVoiceGraph),
    #[error("piper_motor.mapeo: {0}")]
    Mapping(#[source] ErrorMappingOrt),
    #[error("piper_motor.onnx")]
    Onnx(#[source] ErrorOnnx),
    #[error("piper_motor.espeak")]
    Espeak(#[source] ffi_espeak::ErrorEspeak),
    #[error("piper_motor.texto")]
    TextContent,
    #[error("piper_motor.modo_incompatible")]
    ModeIncompatible,
    #[error("piper_motor.cola_llena")]
    QueueFull,
    /// An order that only wanted a free voice, while there is another one.
    #[error("piper_motor.ocupado")]
    Busy,
    #[error("piper_motor.clausula")]
    Clause,
    #[error("piper_motor.identificadores_agotados")]
    IdentifiersExhausted,
    #[error("piper_motor.anuncio_fallido: {id}")]
    AnnouncementFailed {
        id: u64,
        #[source]
        source_object: Box<ErrorPiperEngine>,
    },
    #[error("piper_motor.preparar_tono")]
    PrepareTone(#[source] ffi_rubberband::ErrorRubberband),
    #[error("piper_motor.tono")]
    Tone(#[source] ErrorTone<ffi_rubberband::ErrorRubberband>),
    #[error("piper_motor.sin_pcm")]
    WithoutPcm,
    /// The thread that speaks has ended, or a call to the device does not return.
    #[error("piper_motor.trabajador_detenido")]
    WorkerGone,
}

/// One order from the loop to the worker, with the text copied so that sending it does not
/// allocate.
#[derive(Clone, Copy)]
pub(super) struct Order {
    pub(super) id: u64,
    /// A text keeps its NUL here; the phonemes do not need one.
    pub(super) spoken_text: [u8; IPA_MAX],
    pub(super) length: usize,
    pub(super) clip: Option<KeyClipCharacter>,
    pub(super) mark: MarkGeneration,
    /// Fills the phrase cache without sound; its mark belongs to the hint generation.
    pub(super) silent: bool,
}

impl Order {
    /// An audible order whose text comes later.
    pub(super) const fn blank(id: u64, mark: MarkGeneration) -> Self {
        Self {
            id,
            spoken_text: [0; IPA_MAX],
            length: 0,
            clip: None,
            mark,
            silent: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ModeInput {
    TextContent,
    IpaAdapted,
}

/// The engine: orders through a fixed ring, PCM through another, and the worker on its thread.
pub struct Piper {
    orders: Producer<Order>,
    /// Phrases that may come next, for the cache of the worker.
    hint_orders: Producer<Order>,
    operation_mode: ModeInput,
    pcm: ReaderPcm,
    generations: Arc<CounterGeneration>,
    hints: Arc<CounterGeneration>,
    canceller: Arc<Cancellers>,
    processed_item: Arc<AtomicU64>,
    closed_item: Arc<AtomicBool>,
    /// The thread that waits for PCM; the worker wakes it when publishing.
    consumer: Arc<OnceLock<Thread>>,
    /// The generation to which the PCM that may remain in the ring belongs.
    mark_audio: MarkGeneration,
    /// Number of the last accepted order, as in `Espeak`.
    last_entry: u64,
    last_mark: MarkGeneration,
    /// The first order accepted after the last cut.
    first_entry: u64,
    progress: progress::WorkerProgress,
    threadlet: Option<Thread>,
    lever: Option<JoinHandle<()>>,
    frequency: u32,
}

impl Piper {
    /// The cut control the loop sees.
    #[must_use]
    pub fn control(&self) -> ControlPiper {
        ControlPiper {
            generations: Arc::clone(&self.generations),
            hints: Arc::clone(&self.hints),
            canceller: Arc::clone(&self.canceller),
        }
    }

    /// The PCM frequency, in Hz.
    #[must_use]
    pub const fn frequency(&self) -> u32 {
        self.frequency
    }

    /// The number of the last accepted order; the next one takes the next.
    #[must_use]
    pub const fn last_order(&self) -> u64 {
        self.last_entry
    }

    /// `true` if no valid order remains to process and no PCM to retrieve.
    #[must_use]
    pub fn without_activity(&self) -> bool {
        !self.generations.is_current_item(self.last_mark)
            || (self.processed_item.load(Ordering::Acquire) >= self.last_entry
                && !self.pcm.has_pending_items())
    }

    /// `true` if, since the last query, PCM of a new order has started coming out of the ring:
    /// saying everything then asks for the next line, only once the previous one starts to sound.
    pub(crate) fn take_new_order(&mut self) -> bool {
        self.take_start_order().is_some()
    }

    /// Identity of the pending start, if it belongs to the current generation.
    pub(crate) fn take_start_order(&mut self) -> Option<u64> {
        let startup_state = self.pcm.take_start();
        startup_state.filter(|_| self.generations.is_current_item(self.mark_audio))
    }

    /// Retrieves PCM without mixing orders in a single read.
    pub(crate) fn synthesize_per_order(
        &mut self,
        destination: &mut [f32],
    ) -> Result<ChunkSpeech, ErrorPiperEngine> {
        self.pcm.separate_commands(true);
        let outcome = self.synthesize(destination);
        self.pcm.separate_commands(false);
        outcome
    }

    /// Registers the thread that waits for PCM so the worker wakes it when publishing.
    ///
    /// # Errors
    /// The thread was already registered and it is not this one.
    pub fn register_consumer(&self, threadlet: Thread) -> Result<(), ErrorPiperEngine> {
        if self.consumer.set(threadlet).is_ok() {
            return Ok(());
        }
        Err(ErrorPiperEngine::Strand(std::io::Error::other(
            "otro consumidor ya registrado",
        )))
    }

    /// A cut from the same engine: invalidates what is pending and discards the PCM left in the
    /// ring, so the cut is heard immediately.
    fn cut_audio(&mut self) {
        let mark = self.generations.current_item();
        if let concurrency::ProgressGeneration::AdvancedStage(new_instance) =
            self.generations.advance_from(mark)
        {
            self.mark_audio = new_instance;
        }
        self.canceller.wake();
        self.discard_obsolete();
    }

    fn discard_obsolete(&mut self) {
        self.pcm.discard_obsolete(self.mark_audio);
        self.notify_space();
    }

    fn notify_space(&self) {
        if self.pcm.writer_wait()
            && let Some(threadlet) = self.threadlet.as_ref()
        {
            threadlet.unpark();
        }
    }
    pub(crate) fn start_echo(
        &mut self,
        spoken_text: &str,
        clip: KeyClipCharacter,
    ) -> Result<(), ErrorPiperEngine> {
        self.admit(
            spoken_text,
            Priority::Interrupt,
            Some(clip),
            ModeInput::TextContent,
        )
    }

    /// Enqueues IPA already adapted in an engine created for IPA.
    ///
    /// # Errors
    /// Returns incompatible mode, invalid input, full queue or identifier exhaustion.
    pub fn start_ipa_adapted(
        &mut self,
        ipa: &str,
        precedence: Priority,
    ) -> Result<(), ErrorPiperEngine> {
        self.admit(ipa, precedence, None, ModeInput::IpaAdapted)
    }

    /// Asks for the audio of a phrase that may come next. Any real order drops it.
    pub(crate) fn anticipate(&mut self, spoken_text: &str) {
        let bytes = spoken_text.as_bytes();
        // The audio of a longer phrase has no place to wait.
        if bytes.len() > work::CACHED_TEXT_MAX
            || self.validate_input(ModeInput::TextContent, bytes).is_err()
        {
            return;
        }
        let mut order = Order {
            length: bytes.len(),
            silent: true,
            ..Order::blank(0, self.hints.current_item())
        };
        order.spoken_text[..bytes.len()].copy_from_slice(bytes);
        crate::text_controls::blank_controls(&mut order.spoken_text[..bytes.len()]);
        // Without room the hint is lost, and the phrase is only slower.
        if self.hint_orders.transmit_message(order).is_ok()
            && let Some(threadlet) = self.threadlet.as_ref()
        {
            threadlet.unpark();
        }
    }
}

impl SpeechEngine for Piper {
    type Error = ErrorPiperEngine;

    fn launch(&mut self, spoken_text: &str, precedence: Priority) -> Result<(), Self::Error> {
        self.admit(spoken_text, precedence, None, ModeInput::TextContent)
    }

    fn synthesize(&mut self, destination: &mut [f32]) -> Result<ChunkSpeech, Self::Error> {
        // A cut left the ring with old audio: it is discarded entirely before delivering anything.
        let current_item = self.generations.current_item();
        if current_item != self.mark_audio {
            self.mark_audio = current_item;
            self.discard_obsolete();
            return Ok(ChunkSpeech {
                samples: 0,
                completed_record: true,
            });
        }
        let outcome = self.pcm.read_from(destination, current_item);
        self.notify_space();
        let samples = outcome?;
        let completed_record = samples == 0 && self.without_activity();
        let processed = self.processed_item.load(Ordering::Acquire);
        let stuck = self.progress.is_stuck(processed, samples, Instant::now());
        if stuck && !completed_record {
            return Err(ErrorPiperEngine::WorkerGone);
        }
        Ok(ChunkSpeech {
            samples,
            completed_record,
        })
    }

    fn cancel(&mut self) -> Result<(), Self::Error> {
        self.control().cut_off()
    }
}

#[cfg(test)]
mod test_suite {
    use super::{ErrorPiperEngine, ModelsDaniela, PartsModel, Piper};
    use ffi_espeak::PreparationEspeak;
    use std::sync::atomic::AtomicBool;

    /// Without models, the sole owner of eSpeak is recovered and can be used to speak.
    #[test]
    fn create_without_models_keeps_espeak_as_fallback() {
        let preparation = PreparationEspeak::new_instance().unwrap();
        let outcome = Piper::create_with_backup(
            preparation,
            ModelsDaniela {
                library: "/no/existe/libonnxruntime.so".into(),
                json: std::path::PathBuf::from("/no/existe/voz.json").into(),
                parts: PartsModel::Whole {
                    model: "/no/existe/voz.onnx".into(),
                    speaker: None,
                },
                threads: 0,
                tone: domain::DanielaPitch::default(),
                speed: domain::DanielaSpeed::default(),
                duration: domain::DanielaDuration::default(),
                accelerator: None,
            },
        );
        let Err((ErrorPiperEngine::Model, backup)) = outcome else {
            panic!("el fallo de carga debe devolver la preparación");
        };
        let mut engine = backup.adopt();
        let mut event_signal = false;
        engine
            .synthesize(
                c"a",
                |samples| {
                    event_signal |= samples.iter().any(|demonstration| *demonstration != 0);
                    true
                },
                &AtomicBool::new(false),
            )
            .unwrap();
        assert!(event_signal);
    }
}
