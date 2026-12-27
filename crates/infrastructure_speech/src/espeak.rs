//! eSpeak pull adapter: spsc rings, with no audio output of its own.
//!
//! `PreparacionEspeak::nueva` belongs to startup, before other threads, because of `LC_CTYPE`.
//! `crear` reserves and waits for the worker's startup. `Drop` closes and joins: build and destroy
//! only outside the real-time path. start, cancel and read pcm do not call C, do not reserve and do
//! not wait. Phonemes reserve outside real time; the preparation discards the PCM of the sentinel.
//! After adoption, C runs in `hilo_voz`; `unpark` only notifies. When the pcm deadline expires,
//! only that announcement is discarded. `sintetizar` returns `AnuncioDescartado { id }` once per
//! discard, and can keep being queried. The notices and their invalidation use `ordenes +
//! bloques_pcm + 2` slots; admitting more announcements without draining pcm returns `ColaLlena`.
//! Each read scans those slots at most twice, in addition to its message budget. Request errors are
//! delivered through another ring of double capacity; a synthesis source replaces the discard
//! notice for the same id. The adjustments keep exact results in a window of equal size; a recycled
//! id is invalid. Their failures are notified once per pull.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{JoinHandle, Thread};
use std::time::Instant;

use crate::phonemes::{
    ErrorPhonemes, ErrorValidationText, IdPhonemes, ModePhonemes, RequestPhonemes, StatePhonemes,
    TextValidated, copy_result,
};
use application_layer::{ChunkSpeech, SpeechEngine};
#[cfg(test)]
use concurrency::create_ring;
use concurrency::{
    Consumer, CounterGeneration, ErrorCreationRing, ErrorSending, MarkGeneration, Producer, Reading,
};
use domain::Priority;
use ffi_espeak::{ErrorEspeak, SettingEspeak};

pub(super) mod cache;
mod configuration;
mod consumer;
mod control;
mod daniela_ipa;
mod delivery;
mod engine_error;
mod engine_start;
mod hours;
mod spelling;
mod synthesis_failure;
pub use daniela_ipa::request_ipa_daniela;
mod output_synthesis;
mod places;
mod synthesis;
mod worker;
pub(crate) use engine_start::create_worker_rhvoice;
mod dump_data;
mod validity;

pub use configuration::ConfigurationEspeak;
pub use consumer::ErrorConsumerSpeech;
use delivery::send_pcm;
pub use engine_error::ErrorEngineSpeech;
pub use hours::{
    HoursSpeech, blocks_of_speech, hours_speech, take_new_order, take_start_order, without_activity,
};
pub use spelling::start_spelling;
pub use synthesis_failure::FailureSynthesis;
use thiserror::Error;

const SIZE_BLOCK: usize = 256;
const LIVE: u8 = 0;
const FAILURE_SYNTHESIS: u8 = 2;
const CLOSED: u8 = 3;
const FAILURE_PROTOCOL: u8 = 4;

// Inline text: all the capacity is reserved when the queue is created, never per order.
#[allow(clippy::large_enum_variant)]
enum Order {
    TextContent(OrderText),
    Phonemes(Arc<RequestPhonemes>),
    Setting {
        submission: u64,
        setting: SettingEspeak,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModeSynthesis {
    TextContent,
    Key,
    Spelling(domain::SpellingMode),
}

struct OrderText {
    operation_mode: ModeSynthesis,
    id: u64,
    epoch: MarkGeneration,
    spoken_text: TextValidated,
}

impl OrderText {
    fn new_instance(
        id: u64,
        spoken_text: &str,
        epoch: MarkGeneration,
        operation_mode: ModeSynthesis,
    ) -> Result<Self, ErrorEngineSpeech> {
        if operation_mode == ModeSynthesis::Key && spoken_text.is_empty() {
            return Err(ErrorEngineSpeech::NameKeyEmpty);
        }
        let contents_value = TextValidated::new_item(spoken_text).map_err(error_validation_text)?;
        let order = Self {
            operation_mode,
            id,
            epoch,
            spoken_text: contents_value,
        };
        Ok(order)
    }
}

fn error_validation_text(error: ErrorValidationText) -> ErrorEngineSpeech {
    match error {
        ErrorValidationText::Long => ErrorEngineSpeech::TextLong,
        ErrorValidationText::Nul => ErrorEngineSpeech::TextWithNul,
    }
}

#[derive(Clone, Debug)]
struct ProcessingBlock {
    id: u64,
    epoch: MarkGeneration,
    samples: [f32; SIZE_BLOCK],
    sequence_length: usize,
}

// Inline PCM: reserving one box per block would break the fast-path contract.
#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
enum MessageText {
    Pcm(ProcessingBlock),
    End(u64, MarkGeneration),
}

#[derive(Default)]
struct Cutoff {
    hasta: u64,
    preserve: u64,
}

impl Cutoff {
    fn stops(&self, id: u64) -> bool {
        id != 0 && id <= self.hasta && id != self.preserve
    }
}

// The id is published after enqueuing and the pending state. The worker does not touch the slot
// until it acquires that id; a pending slot is never recycled.
#[derive(Default)]
struct ResultSetting {
    id: AtomicU64,
    current_status: AtomicU8,
}
const SETTING_PENDING: u8 = 0;
const SETTING_APPLIED: u8 = 1;
const SETTING_FAILED: u8 = 2;

#[derive(Debug)]
enum FailureOrder {
    Announcement {
        id: u64,
        source_object: ErrorEspeak,
    },
    Rhvoice {
        id: u64,
        source_object: ffi_rhvoice::ErrorRhvoice,
    },
    Setting {
        submission: u64,
        source_object: ErrorEspeak,
    },
}

#[derive(Default)]
struct Shared {
    /// Blocks that found no place, for the test of the retry.
    #[cfg(test)]
    full_sends: std::sync::atomic::AtomicU32,
    close_out: AtomicBool,
    exhausted: AtomicBool,
    epoch: CounterGeneration,
    current_status: AtomicU8,
    accepted: AtomicU64,
    settings: Box<[ResultSetting]>,
    setting_notified: AtomicU64,
    audit: AtomicU64,
    hasta: AtomicU64,
    preserve: AtomicU64,
    consumed_values: AtomicU64,
    failure: Arc<OnceLock<ErrorEspeak>>,
    processed: AtomicU64,
    terminal_id: AtomicU64,
    discarded_items: Box<[AtomicU64]>,
    consumer: consumer::ConsumerWakeable,
    /// Zero for the worker's times; `None` in tests without an engine.
    base: Option<Instant>,
    /// The fixed record of the worker's times per order.
    hours: Box<[hours::HoursOrder]>,
    /// Accumulated audio counters of the worker.
    metrics: hours::MetricsSpeech,
}

impl Shared {
    fn capacity_limited(buffer_capacity: usize) -> Result<Self, ErrorEngineSpeech> {
        let mut discarded_items = Vec::new();
        discarded_items
            .try_reserve_exact(buffer_capacity)
            .map_err(|_| ErrorEngineSpeech::Ring(ErrorCreationRing::ReserveFailed))?;
        discarded_items.resize_with(buffer_capacity, || AtomicU64::new(0));
        let mut settings = Vec::new();
        settings
            .try_reserve_exact(buffer_capacity)
            .map_err(|_| ErrorEngineSpeech::Ring(ErrorCreationRing::ReserveFailed))?;
        settings.resize_with(buffer_capacity, ResultSetting::default);
        Ok(Self {
            discarded_items: discarded_items.into_boxed_slice(),
            settings: settings.into_boxed_slice(),
            hours: hours::make(buffer_capacity)?,
            base: Some(Instant::now()),
            ..Self::default()
        })
    }

    fn discard_notice(&self, id: u64) -> &AtomicU64 {
        // Only as many non-recycled ids as preassigned slots are admitted.
        let item_index = usize::try_from(id % self.discarded_items.len() as u64).unwrap_or(0);
        &self.discarded_items[item_index]
    }

    fn setting(&self, submission: u64) -> &ResultSetting {
        let item_index = usize::try_from(submission % self.settings.len() as u64).unwrap_or(0);
        &self.settings[item_index]
    }

    fn discarded(&self, id: u64) -> bool {
        !self.discarded_items.is_empty() && self.discard_notice(id).load(Ordering::Acquire) == id
    }

    fn current_state(&self, epoch: MarkGeneration) -> bool {
        !self.close_out.load(Ordering::Acquire)
            && !self.exhausted.load(Ordering::Acquire)
            && self.epoch.is_current_item(epoch)
            && !self.exhausted.load(Ordering::Acquire)
            && !self.close_out.load(Ordering::Acquire)
    }

    // Single-writer seqlock. An unstable read does not cancel; the next callback queries again. The
    // consumer uses its local copy, which is always coherent.
    fn cancelled_request(&self, id: u64) -> bool {
        let before = self.audit.load(Ordering::SeqCst);
        if !before.is_multiple_of(2) {
            return false;
        }
        let cutoff = Cutoff {
            hasta: self.hasta.load(Ordering::SeqCst),
            preserve: self.preserve.load(Ordering::SeqCst),
        };
        let after = self.audit.load(Ordering::SeqCst);
        before == after && cutoff.stops(id)
    }

    fn publish_value(&self, cutoff: &Cutoff, audit: u64) {
        self.audit.store(audit - 1, Ordering::SeqCst);
        self.preserve.store(cutoff.preserve, Ordering::SeqCst);
        self.hasta.store(cutoff.hasta, Ordering::SeqCst);
        self.audit.store(audit, Ordering::SeqCst);
    }

    fn fail_operation(&self, error: ErrorEspeak) {
        let _ = self.failure.set(error);
        self.current_status
            .store(FAILURE_SYNTHESIS, Ordering::Release);
        self.consumer.wake();
    }

    fn error(&self) -> Option<ErrorEngineSpeech> {
        if self.exhausted.load(Ordering::Acquire) {
            return Some(ErrorEngineSpeech::GenerationExhausted);
        }
        if self.close_out.load(Ordering::Acquire) {
            return Some(ErrorEngineSpeech::Disconnected);
        }
        match self.current_status.load(Ordering::Acquire) {
            LIVE => None,
            FAILURE_SYNTHESIS => Some(ErrorEngineSpeech::Synthesis(FailureSynthesis(Arc::clone(
                &self.failure,
            )))),
            FAILURE_PROTOCOL => Some(ErrorEngineSpeech::Protocol),
            _ => Some(ErrorEngineSpeech::Disconnected),
        }
    }
}

/// Independent cut control; it is created outside the input path.
#[derive(Clone)]
pub struct ControlSpeech {
    shared_value: Arc<Shared>,
    wake: Thread,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ErrorControlSpeech {
    #[error("voz.desconectado")]
    ClosedItem,
    #[error("voz.generacion_agotada")]
    GenerationExhausted,
}

impl ControlSpeech {
    /// Invalidates earlier work without calling c or waiting for the worker.
    /// # Errors
    /// Returns the worker's terminal close, or the terminal exhaustion of generations.
    pub fn cut_off(&self) -> Result<(), ErrorControlSpeech> {
        if self.shared_value.exhausted.load(Ordering::Acquire) {
            return Err(ErrorControlSpeech::GenerationExhausted);
        }
        if self.shared_value.close_out.load(Ordering::Acquire)
            || self.shared_value.current_status.load(Ordering::Acquire) != LIVE
        {
            return Err(ErrorControlSpeech::ClosedItem);
        }
        self.finish_progress(self.shared_value.epoch.move_ahead())
    }

    // Also centralizes the terminal failure: the last valid value stops being current.
    fn finish_progress(&self, advance: Option<MarkGeneration>) -> Result<(), ErrorControlSpeech> {
        if advance.is_none() {
            self.shared_value.exhausted.store(true, Ordering::Release);
            self.wake.unpark();
            return Err(ErrorControlSpeech::GenerationExhausted);
        }
        self.wake.unpark();
        Ok(())
    }
}

impl application_layer::CutoffImmediate for ControlSpeech {
    type Error = ErrorControlSpeech;

    fn cut_off(&self) -> Result<(), Self::Error> {
        ControlSpeech::cut_off(self)
    }
}

/// Single front end: `&mut self` serializes acceptance and cancellation.
///
/// Replacing keeps the order being read, or the first one waiting if none has been read yet, and
/// discards the others. A cut counts as activity any accepted announcement that has not finished
/// being read. Rejection by validation, capacity or cut does not change the previous policy. Each
/// pcm carries an id; the read discards even blocks published during the interval between the
/// enqueuing of an interrupt and the publication of its cut.
pub struct Espeak {
    orders: Producer<Order>,
    pcm: Consumer<MessageText>,
    failures: Consumer<FailureOrder>,
    failure_next: Option<FailureOrder>,
    shared_value: Arc<Shared>,
    threadlet: Option<JoinHandle<()>>,
    wake: Thread,
    frequency: u32,
    last_entry: u64,
    last_request_setting: u64,
    last_end: u64,
    last_discard_notified: u64,
    last_epoch: Option<MarkGeneration>,
    /// Tracking of the step from one order to the next.
    tracking: hours::Tracking,
    start_epoch: u64,
    audit: u64,
    cutoff: Cutoff,
    partial: Option<ProcessingBlock>,
    item_position: usize,
    budget: usize,
    error_pending: Option<ErrorEngineSpeech>,
    last_id_phonemes: u64,
    phoneme_pending: Option<Arc<RequestPhonemes>>,
}

impl Espeak {
    #[must_use]
    pub fn frequency(&self) -> u32 {
        self.frequency
    }

    /// A clone for control from another thread; create and destroy outside input. It admits a
    /// validated adjustment without calling c, reserving, or interrupting the current voice. It is
    /// applied in FIFO order before the later texts and survives ordinary cuts. It does not change
    /// a phrase in progress: the caller may cut explicitly if it needs to.
    /// # Errors
    /// Returns terminal state, full queue, or exhaustion of requests, without changing the cut.
    pub fn adjust(&mut self, setting: SettingEspeak) -> Result<u64, ErrorEngineSpeech> {
        if let Some(error) = self.shared_value.error() {
            return Err(error);
        }
        let submission = self
            .last_request_setting
            .checked_add(1)
            .ok_or(ErrorEngineSpeech::IdentifiersExhausted)?;
        let slot_index = self.shared_value.setting(submission);
        let previous = slot_index.id.load(Ordering::Acquire);
        let current_status = slot_index.current_status.load(Ordering::Acquire);
        if previous != 0
            && (current_status == SETTING_PENDING
                || (current_status == SETTING_FAILED
                    && previous > self.shared_value.setting_notified.load(Ordering::Acquire)))
        {
            return Err(ErrorEngineSpeech::QueueFull);
        }
        self.orders
            .transmit_message(Order::Setting {
                submission,
                setting,
            })
            .map_err(|error| error_sending_order(&error))?;
        slot_index
            .current_status
            .store(SETTING_PENDING, Ordering::Relaxed);
        slot_index.id.store(submission, Ordering::Release);
        self.last_request_setting = submission;
        self.wake.unpark();
        Ok(submission)
    }

    /// Confirms successful application in c; admitting a request does not confirm it yet.
    /// # Errors
    /// Only queries the window of the last `ordenes + bloques_pcm + 2` requests. Rejects ids that
    /// were not admitted or were recycled; a later success does not confirm a failure.
    /// `AjusteFallido` keeps the identity; its cause is delivered once per pull as `FalloAjuste`,
    /// even if this function has not been queried yet.
    pub fn setting_applied(&self, submission: u64) -> Result<bool, ErrorEngineSpeech> {
        if submission == 0 || submission > self.last_request_setting {
            return Err(ErrorEngineSpeech::RequestSettingInvalidates);
        }
        if let Some(error) = self.shared_value.error() {
            return Err(error);
        }
        let slot_index = self.shared_value.setting(submission);
        if slot_index.id.load(Ordering::Acquire) != submission {
            return Err(ErrorEngineSpeech::RequestSettingInvalidates);
        }
        match slot_index.current_status.load(Ordering::Acquire) {
            SETTING_APPLIED => Ok(true),
            SETTING_FAILED => Err(ErrorEngineSpeech::SettingFailed { submission }),
            _ => Ok(false),
        }
    }

    /// Admits a bounded request in `hilo_voz`; does not wait for the result. Every request reserves
    /// its arc outside the real-time path.
    ///
    /// # Errors
    /// Returns busy, validation, expired deadline, disconnection, full queue or exhausted id.
    pub fn request_phonemes(
        &mut self,
        spoken_text: &str,
        deadline: Instant,
    ) -> Result<IdPhonemes, ErrorPhonemes> {
        self.request_phonemes_mode(spoken_text, deadline, ModePhonemes::Original)
    }

    fn request_phonemes_mode(
        &mut self,
        spoken_text: &str,
        deadline: Instant,
        operation_mode: ModePhonemes,
    ) -> Result<IdPhonemes, ErrorPhonemes> {
        if self.phoneme_pending.is_some() {
            return Err(ErrorPhonemes::Busy);
        }
        let contents_value = TextValidated::new_item(spoken_text).map_err(|error| match error {
            ErrorValidationText::Long => ErrorPhonemes::TextLong,
            ErrorValidationText::Nul => ErrorPhonemes::TextWithNul,
        })?;
        if deadline <= Instant::now() {
            return Err(ErrorPhonemes::DeadlineExpired);
        }
        if self.phonemes_closed() {
            return Err(ErrorPhonemes::Disconnected);
        }
        let id = IdPhonemes::new_item(
            self.last_id_phonemes
                .checked_add(1)
                .ok_or(ErrorPhonemes::IdExhausted)?,
        );
        let submission = Arc::new(RequestPhonemes::with_mode(
            id,
            contents_value,
            deadline,
            self.shared_value.epoch.current_item(),
            operation_mode,
        ));
        self.orders
            .transmit_message(Order::Phonemes(Arc::clone(&submission)))
            .map_err(|error| match error {
                ErrorSending::Filled(_) => ErrorPhonemes::QueueFull,
                ErrorSending::ConsumerClosed(_) => ErrorPhonemes::Disconnected,
            })?;
        self.last_id_phonemes = id.input_value();
        self.phoneme_pending = Some(submission);
        self.wake.unpark();
        Ok(id)
    }

    /// Queries without waiting; keeps the result if the destination is small.
    ///
    /// # Errors
    /// Returns terminal error, invalid id or insufficient capacity. When it returns an error due to
    /// a cut during the copy, it erases the prefix written to the destination.
    pub fn collect_phonemes(
        &mut self,
        id: IdPhonemes,
        destination: &mut [u8],
    ) -> Result<StatePhonemes, ErrorPhonemes> {
        let Some(submission) = self.phoneme_pending.as_ref() else {
            return Err(ErrorPhonemes::IdInvalid);
        };
        if submission.id != id {
            return Err(ErrorPhonemes::IdInvalid);
        }
        let submission = Arc::clone(submission);
        if let Some(error) = submission
            .terminal(
                Instant::now(),
                self.phonemes_closed(),
                self.shared_value.current_state(submission.epoch),
            )
            .map(|error| error.publicly_available())
        {
            submission.cancel.store(true, Ordering::Release);
            self.phoneme_pending = None;
            return Err(error);
        }
        let response = copy_result(submission.outcome.get(), destination);
        match response {
            Ok(StatePhonemes::Pending) => Ok(StatePhonemes::Pending),
            Ok(StatePhonemes::Ready { sequence_length }) => {
                if let Some(error) = submission
                    .terminal(
                        Instant::now(),
                        self.phonemes_closed(),
                        self.shared_value.current_state(submission.epoch),
                    )
                    .map(|error| error.publicly_available())
                {
                    submission.cancel.store(true, Ordering::Release);
                    destination[..sequence_length].fill(0);
                    self.phoneme_pending = None;
                    Err(error)
                } else {
                    self.phoneme_pending = None;
                    Ok(StatePhonemes::Ready { sequence_length })
                }
            }
            Err(error @ ErrorPhonemes::BufferSmall { .. }) => Err(error),
            Err(error) => {
                self.phoneme_pending = None;
                Err(error)
            }
        }
    }

    /// Cancels cooperatively and wakes the thread that owns eSpeak.
    ///
    /// # Errors
    /// Returns `IdInvalido` if there is no longer a pending request with that id.
    pub fn cancel_phonemes(&mut self, id: IdPhonemes) -> Result<(), ErrorPhonemes> {
        let Some(submission) = self.phoneme_pending.as_ref() else {
            return Err(ErrorPhonemes::IdInvalid);
        };
        if submission.id != id {
            return Err(ErrorPhonemes::IdInvalid);
        }
        submission.cancel.store(true, Ordering::Release);
        self.wake.unpark();
        Ok(())
    }

    fn phonemes_closed(&self) -> bool {
        self.shared_value.close_out.load(Ordering::Acquire)
            || self.shared_value.exhausted.load(Ordering::Acquire)
            || self.shared_value.current_status.load(Ordering::Acquire) != LIVE
    }

    /// Admits a key name with the same queue, priority and epochs as the text. The C-specific API
    /// is only called in `hilo_voz`; it does not resolve the keyboard map nor guarantee translation
    /// of all names. The borrowed name is not retained.
    /// # Errors
    /// Keeps the validation, full queue, busy low priority and terminal failures of the text.
    pub fn start_key(
        &mut self,
        object_name: &str,
        precedence: Priority,
    ) -> Result<(), ErrorEngineSpeech> {
        self.admit(object_name, precedence, ModeSynthesis::Key)
    }

    fn admit(
        &mut self,
        spoken_text: &str,
        precedence: Priority,
        operation_mode: ModeSynthesis,
    ) -> Result<(), ErrorEngineSpeech> {
        let id = self
            .last_entry
            .checked_add(1)
            .ok_or(ErrorEngineSpeech::IdentifiersExhausted)?;
        let epoch = self.shared_value.epoch.current_item();
        let order = Order::TextContent(OrderText::new_instance(
            id,
            spoken_text,
            epoch,
            operation_mode,
        )?);
        if let Some(error) = self.shared_value.error() {
            return Err(error);
        }
        if precedence == Priority::Removal && !self.without_activity() {
            return Err(ErrorEngineSpeech::Busy);
        }
        // Each discard keeps its id until no PCM of its own remains to consume.
        if !self.place_for(id) {
            return Err(ErrorEngineSpeech::QueueFull);
        }
        let audit = self.next_review()?;
        let start_epoch = if self.last_epoch == Some(epoch) {
            self.start_epoch
        } else {
            id
        };
        self.orders
            .transmit_message(order)
            .map_err(|error| error_sending_order(&error))?;
        match precedence {
            Priority::Interrupt => {
                self.cutoff = Cutoff {
                    hasta: self.last_entry,
                    preserve: 0,
                }
            }
            Priority::Replace => {
                self.cutoff = Cutoff {
                    hasta: self.last_entry,
                    preserve: self.next_to_sound(start_epoch),
                }
            }
            Priority::Enqueue | Priority::Removal => {}
        }
        self.last_entry = id;
        self.last_epoch = Some(epoch);
        self.start_epoch = start_epoch;
        self.audit = audit;
        self.shared_value.publish_value(&self.cutoff, audit);
        // Acceptance barrier: the worker does not process the order before the cut.
        self.shared_value.accepted.store(id, Ordering::Release);
        self.wake.unpark();
        Ok(())
    }

    // Two bounded scans per call; the source arrives through another ring because pcm may be full.
    // The cause notice replaces the discard of the same id.
    fn collect_discard(&mut self) -> Option<ErrorEngineSpeech> {
        let processed = self.shared_value.processed.load(Ordering::Acquire);
        // The terminal id is published before being processed; only that invalidation is excluded,
        // keeping the causes and timeouts of earlier orders.
        let terminal_id = self.shared_value.terminal_id.load(Ordering::Acquire);
        if self.failure_next.is_none()
            && let Reading::Element(failure) = self.failures.receive()
        {
            self.failure_next = Some(failure);
        }
        if matches!(self.failure_next, Some(FailureOrder::Setting { .. }))
            && let Some(FailureOrder::Setting {
                submission,
                source_object,
            }) = self.failure_next.take()
        {
            self.shared_value
                .setting_notified
                .store(submission, Ordering::Release);
            return Some(ErrorEngineSpeech::FailureSetting {
                submission,
                source_object,
            });
        }
        let id = self
            .shared_value
            .discarded_items
            .iter()
            .map(|slot_index| slot_index.load(Ordering::Acquire))
            .filter(|id| *id > self.last_discard_notified && *id <= processed && *id != terminal_id)
            .min()?;
        self.last_discard_notified = id;
        Some(self.collect_failure_announcement(id))
    }

    fn collect_failure_announcement(&mut self, id: u64) -> ErrorEngineSpeech {
        match self.failure_next.as_ref() {
            Some(
                FailureOrder::Announcement {
                    id: delivered_value,
                    ..
                }
                | FailureOrder::Rhvoice {
                    id: delivered_value,
                    ..
                },
            ) if *delivered_value == id => {}
            _ => return ErrorEngineSpeech::AnnouncementDiscarded { id },
        }
        match self.failure_next.take() {
            Some(FailureOrder::Announcement { source_object, .. }) => {
                ErrorEngineSpeech::AnnouncementFailed { id, source_object }
            }
            Some(FailureOrder::Rhvoice { source_object, .. }) => {
                ErrorEngineSpeech::AnnouncementRhvoice { id, source_object }
            }
            _ => ErrorEngineSpeech::Protocol,
        }
    }
}

impl Espeak {
    /// Removes PCM without mixing orders; keeps the start of the delivered order.
    pub(crate) fn synthesize_per_order(
        &mut self,
        destination: &mut [f32],
    ) -> Result<ChunkSpeech, ErrorEngineSpeech> {
        self.tracking.separate = true;
        let outcome = self.synthesize(destination);
        self.tracking.separate = false;
        outcome
    }
}

impl SpeechEngine for Espeak {
    type Error = ErrorEngineSpeech;

    fn launch(&mut self, spoken_text: &str, precedence: Priority) -> Result<(), Self::Error> {
        self.admit(spoken_text, precedence, ModeSynthesis::TextContent)
    }

    fn cancel(&mut self) -> Result<(), Self::Error> {
        // Idempotency also when the revisions are exhausted.
        if self.cutoff.hasta == self.last_entry && self.cutoff.preserve == 0 {
            return Ok(());
        }
        let audit = match self.next_review() {
            Ok(audit) => audit,
            Err(error) => {
                self.cutoff = Cutoff {
                    hasta: self.last_entry,
                    preserve: 0,
                };
                self.partial = None;
                self.item_position = 0;
                self.shared_value.close_out.store(true, Ordering::Release);
                self.wake.unpark();
                return Err(error);
            }
        };
        self.cutoff = Cutoff {
            hasta: self.last_entry,
            preserve: 0,
        };
        self.audit = audit;
        self.shared_value.publish_value(&self.cutoff, audit);
        self.wake.unpark();
        Ok(())
    }

    fn synthesize(&mut self, destination: &mut [f32]) -> Result<ChunkSpeech, Self::Error> {
        if let Some(error) = self.error_pending.take() {
            return Err(error);
        }
        if self.shared_value.close_out.load(Ordering::Acquire) {
            return Err(self
                .shared_value
                .error()
                .unwrap_or(ErrorEngineSpeech::Disconnected));
        }
        // Take before draining: a later gap proves that no PCM of those ids remains. Includes
        // orders skipped by a cut, which do not publish Fin.
        let processed = self.shared_value.processed.load(Ordering::Acquire);
        if let Some(error) = self.collect_discard() {
            return Err(error);
        }
        self.discard_start_obsolete();
        let mut written_items = 0;
        let mut blank = false;
        // Fixed budget: a producer that fills the ring does not lengthen the call.
        for _ in 0..self.budget {
            if self.partial.is_some() {
                if !self.process_partial(destination, &mut written_items) {
                    break;
                }
            } else {
                match self.take_message() {
                    Reading::Element(()) => {}
                    Reading::Blank => {
                        blank = true;
                        break;
                    }
                    Reading::Disconnected => {
                        // Acquiring the terminal before the second scan ensures that the earlier
                        // causes published by the worker are observed.
                        let terminal = self
                            .shared_value
                            .error()
                            .unwrap_or(ErrorEngineSpeech::Disconnected);
                        let error = self.collect_discard().unwrap_or(terminal);
                        if written_items > 0 {
                            self.error_pending = Some(error);
                            return Ok(ChunkSpeech {
                                samples: written_items,
                                completed_record: false,
                            });
                        }
                        return Err(error);
                    }
                }
            }
        }
        if blank && self.partial.is_none() {
            self.last_end = self.last_end.max(processed);
        }
        // An error after a prefix is deferred to the next call, with no data. Capturing the
        // terminal before scanning allows acquiring its causal boundary; the earlier notices are
        // delivered before the engine's failure.
        let terminal = self.shared_value.error();
        if let Some(error) = self.collect_discard().or(terminal) {
            if written_items == 0 {
                return Err(error);
            }
            self.error_pending = Some(error);
            return Ok(ChunkSpeech {
                samples: written_items,
                completed_record: false,
            });
        }
        Ok(ChunkSpeech {
            samples: written_items,
            completed_record: blank && self.partial.is_none() && self.without_activity(),
        })
    }
}

impl Drop for Espeak {
    fn drop(&mut self) {
        self.shared_value.close_out.store(true, Ordering::Release);
        self.wake.unpark();
        if let Some(threadlet) = self.threadlet.take() {
            let _ = threadlet.join();
        }
    }
}

fn error_sending_order(error: &ErrorSending<Order>) -> ErrorEngineSpeech {
    match error {
        ErrorSending::Filled(_) => ErrorEngineSpeech::QueueFull,
        ErrorSending::ConsumerClosed(_) => ErrorEngineSpeech::Disconnected,
    }
}

// A single attempt for engine states; keeps both causes if it fails.
fn recover_failure(
    engine: &mut ffi_espeak::EngineEspeak,
    error: ErrorEspeak,
) -> Result<ErrorEspeak, ErrorEspeak> {
    if error.is_of_request() {
        return Ok(error);
    }
    if !error.allows_restore() {
        return Err(error);
    }
    match engine.restore_output() {
        Ok(()) => Ok(error),
        Err(recovery) => Err(ErrorEspeak::Recovery {
            origin_state: Box::new(error),
            recovery: Box::new(recovery),
        }),
    }
}

fn publish_failure(
    failures: &mut Producer<FailureOrder>,
    failure: FailureOrder,
    shared_value: &Shared,
) {
    // Admission retains at most N failures per class until their notice is collected. Filling up
    // would indicate a protocol violation, never a way to hide the result.
    if failures.transmit_message(failure).is_err() {
        shared_value
            .current_status
            .store(FAILURE_PROTOCOL, Ordering::Release);
    }
}

fn apply_setting(
    submission: u64,
    setting: SettingEspeak,
    shared_value: &Shared,
    apply: impl FnOnce(SettingEspeak) -> Result<(), ErrorEspeak>,
) -> Result<(), ErrorEspeak> {
    apply(setting)?;
    shared_value
        .setting(submission)
        .current_status
        .store(SETTING_APPLIED, Ordering::Release);
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // los fallos de preparación deben fallar la prueba.
mod test_suite {
    use std::thread;
    use std::time::Duration;

    use super::*;

    // Tests the real front end and both rings without consuming the global cycle c.
    pub(super) fn scenario(
        buffer_capacity: usize,
    ) -> (Espeak, Consumer<Order>, Producer<MessageText>) {
        let (orders, receive) = create_ring(buffer_capacity).unwrap();
        let (transmit_message, pcm) = create_ring(16).unwrap();
        let (_failures_send, failures) = create_ring(2 * (buffer_capacity + 18)).unwrap();
        let engine = Espeak {
            orders,
            pcm,
            failures,
            failure_next: None,
            shared_value: Arc::new(Shared::capacity_limited(buffer_capacity + 18).unwrap()),
            threadlet: None,
            wake: thread::current(),
            frequency: 22050,
            last_entry: 0,
            last_request_setting: 0,
            last_end: 0,
            last_discard_notified: 0,
            last_epoch: None,
            tracking: hours::Tracking::default(),
            start_epoch: 0,
            audit: 0,
            cutoff: Cutoff::default(),
            partial: None,
            item_position: 0,
            budget: 64,
            error_pending: None,
            last_id_phonemes: 0,
            phoneme_pending: None,
        };
        (engine, receive, transmit_message)
    }

    #[test]
    fn identified_start_separates_commands_and_preserves_partial_data() {
        let (mut engine, _commands, mut pcm) = scenario(4);
        pcm.transmit_message(block_segment(1, &[1.0, 1.0])).unwrap();
        pcm.transmit_message(block_segment(2, &[2.0, 2.0])).unwrap();
        let mut output_result = [0.0; 4];
        assert_eq!(
            engine
                .synthesize_per_order(&mut output_result)
                .unwrap()
                .samples,
            2
        );
        assert_eq!(&output_result[..2], &[1.0, 1.0]);
        assert_eq!(take_start_order(&mut engine), Some(1));
        assert_eq!(
            engine
                .synthesize_per_order(&mut output_result[..1])
                .unwrap()
                .samples,
            1
        );
        assert_eq!(output_result[0], 2.0);
        assert_eq!(take_start_order(&mut engine), Some(2));
        assert_eq!(
            engine
                .synthesize_per_order(&mut output_result)
                .unwrap()
                .samples,
            1
        );
        assert_eq!(take_start_order(&mut engine), None);
    }

    #[test]
    fn normal_reading_mixes_commands_and_remembers_last_start() {
        let (mut engine, _commands, mut pcm) = scenario(4);
        pcm.transmit_message(block_segment(1, &[1.0, 1.0])).unwrap();
        pcm.transmit_message(block_segment(2, &[2.0, 2.0])).unwrap();
        let mut output_result = [0.0; 4];
        assert_eq!(engine.synthesize(&mut output_result).unwrap().samples, 4);
        assert_eq!(output_result, [1.0, 1.0, 2.0, 2.0]);
        assert_eq!(take_start_order(&mut engine), Some(2));
    }

    pub(super) fn receive_text(orders: &mut Consumer<Order>) -> OrderText {
        let Reading::Element(Order::TextContent(order)) = orders.receive() else {
            panic!("falta orden de texto");
        };
        order
    }
    pub(super) fn epoch_initial() -> MarkGeneration {
        CounterGeneration::new_item().current_item()
    }
    pub(super) fn block_segment(id: u64, input_values: &[f32]) -> MessageText {
        block_in_epoch(id, epoch_initial(), input_values)
    }
    pub(super) fn block_in_epoch(
        id: u64,
        epoch: MarkGeneration,
        input_values: &[f32],
    ) -> MessageText {
        let mut samples = [0.0; SIZE_BLOCK];
        samples[..input_values.len()].copy_from_slice(input_values);
        MessageText::Pcm(ProcessingBlock {
            id,
            epoch,
            samples,
            sequence_length: input_values.len(),
        })
    }

    #[test]
    fn validation_does_not_invalidate_accepted_announcement() {
        let (mut engine, _commands, _pcm) = scenario(4);
        engine.launch("anterior", Priority::Enqueue).unwrap();
        assert!(matches!(
            engine.launch("a\0b", Priority::Interrupt),
            Err(ErrorEngineSpeech::TextWithNul)
        ));
        assert!(matches!(
            engine.launch(&"a".repeat(4097), Priority::Interrupt),
            Err(ErrorEngineSpeech::TextLong)
        ));
        assert_eq!(engine.last_entry, 1);
        assert!(!engine.cutoff.stops(1));
        assert_eq!(
            OrderText::new_instance(
                2,
                &"a".repeat(4096),
                epoch_initial(),
                ModeSynthesis::TextContent
            )
            .unwrap()
            .spoken_text
            .sequence_length,
            4096
        );
    }

    #[test]
    fn full_queue_does_not_publish_cutoff() {
        let (mut engine, _commands, _pcm) = scenario(1);
        engine.launch("uno", Priority::Enqueue).unwrap();
        assert!(matches!(
            engine.launch("dos", Priority::Interrupt),
            Err(ErrorEngineSpeech::QueueFull)
        ));
        assert_eq!(engine.last_entry, 1);
        assert!(!engine.shared_value.cancelled_request(1));
        assert_eq!(engine.shared_value.accepted.load(Ordering::Acquire), 1);
    }

    #[test]
    fn replacement_keeps_active_drops_pending_and_queues_fifo() {
        let (mut engine, mut orders, _pcm) = scenario(4);
        engine.launch("uno", Priority::Enqueue).unwrap();
        engine.launch("dos", Priority::Enqueue).unwrap();
        engine.launch("tres", Priority::Replace).unwrap();
        assert!(!engine.shared_value.cancelled_request(1));
        assert!(engine.shared_value.cancelled_request(2));
        assert!(!engine.shared_value.cancelled_request(3));
        for id in 1..=3 {
            let order = receive_text(&mut orders);
            assert_eq!(order.id, id);
        }
        engine.launch("cuatro", Priority::Interrupt).unwrap();
        for id in 1..=3 {
            assert!(engine.shared_value.cancelled_request(id));
        }
        assert!(!engine.shared_value.cancelled_request(4));
    }

    #[test]
    fn replacement_does_not_revive_cancelled_active_item() {
        let (mut engine, _commands, _pcm) = scenario(4);
        engine.launch("uno", Priority::Enqueue).unwrap();
        engine.cancel().unwrap();
        engine.launch("dos", Priority::Replace).unwrap();
        assert!(engine.shared_value.cancelled_request(1));
    }

    #[test]
    fn removal_waits_for_explicit_end_not_underflow() {
        let (mut engine, _commands, mut pcm) = scenario(4);
        engine.launch("uno", Priority::Removal).unwrap();
        let mut destination = [0.0; 4];
        assert_eq!(
            engine.synthesize(&mut destination).unwrap(),
            ChunkSpeech {
                samples: 0,
                completed_record: false
            }
        );
        assert!(matches!(
            engine.launch("dos", Priority::Removal),
            Err(ErrorEngineSpeech::Busy)
        ));
        pcm.transmit_message(MessageText::End(1, epoch_initial()))
            .unwrap();
        assert!(
            engine
                .synthesize(&mut destination)
                .unwrap()
                .completed_record
        );
        engine.launch("dos", Priority::Removal).unwrap();
    }

    #[test]
    fn preserves_partial_audio_and_discards_pcm_published_before_cutoff() {
        let (mut engine, _commands, mut pcm) = scenario(4);
        engine.launch("uno", Priority::Enqueue).unwrap();
        pcm.transmit_message(block_segment(1, &[0.1, 0.2, 0.3]))
            .unwrap();
        let mut one = [0.0];
        assert_eq!(engine.synthesize(&mut one).unwrap().samples, 1);
        assert_eq!(one.map(f32::to_bits), [0.1_f32.to_bits()]);
        engine.launch("dos", Priority::Interrupt).unwrap();
        pcm.transmit_message(block_segment(1, &[0.4])).unwrap();
        pcm.transmit_message(block_segment(2, &[0.5, 0.6])).unwrap();
        pcm.transmit_message(MessageText::End(2, epoch_initial()))
            .unwrap();
        let mut destination = [9.0; 4];
        let audio_chunk = engine.synthesize(&mut destination).unwrap();
        assert_eq!(
            audio_chunk,
            ChunkSpeech {
                samples: 2,
                completed_record: true
            }
        );
        assert_eq!(
            destination.map(f32::to_bits),
            [0.5_f32, 0.6, 9.0, 9.0].map(f32::to_bits)
        );
    }

    #[test]
    fn budget_discards_old_blocks_on_read_and_delivers_new_epoch_next_turn() {
        let (mut engine, mut orders, mut pcm) = scenario(4);
        engine.launch("viejo", Priority::Enqueue).unwrap();
        let former = receive_text(&mut orders);
        pcm.transmit_message(block_in_epoch(former.id, former.epoch, &[0.1, 0.2]))
            .unwrap();
        assert_eq!(engine.synthesize(&mut [0.0]).unwrap().samples, 1);

        let epoch_old = former.epoch;
        engine.control().cut_off().unwrap();
        engine.launch("nuevo", Priority::Enqueue).unwrap();
        let new_item = receive_text(&mut orders);
        assert_ne!(new_item.epoch, epoch_old);
        pcm.transmit_message(block_in_epoch(1, epoch_old, &[0.3]))
            .unwrap();
        pcm.transmit_message(block_in_epoch(1, epoch_old, &[0.4]))
            .unwrap();
        pcm.transmit_message(block_in_epoch(new_item.id, new_item.epoch, &[0.75, -0.5]))
            .unwrap();
        pcm.transmit_message(MessageText::End(new_item.id, new_item.epoch))
            .unwrap();

        // Tres vueltas alcanzan a limpiar el parcial y retirar dos bloques obsoletos.
        engine.budget = 3;
        let mut destination = [9.0; 4];
        let without_prefix_old = engine.synthesize(&mut destination).unwrap();
        assert_eq!(without_prefix_old.samples, 0);
        assert!(!without_prefix_old.completed_record);
        assert_eq!(destination, [9.0; 4]);

        // The valid block comes out on the next call without enlarging the budget.
        let new_chunk = engine.synthesize(&mut destination).unwrap();
        assert_eq!(new_chunk.samples, 2);
        assert!(!new_chunk.completed_record);
        assert_eq!(&destination[..2], &[0.75, -0.5]);
        assert_eq!(&destination[2..], &[9.0, 9.0]);
        assert!(
            engine
                .synthesize(&mut destination)
                .unwrap()
                .completed_record
        );
    }

    #[test]
    fn disconnect_preserves_prefix_then_returns_error() {
        let (mut engine, _commands, mut pcm) = scenario(4);
        engine.launch("uno", Priority::Enqueue).unwrap();
        pcm.transmit_message(block_segment(1, &[0.25])).unwrap();
        drop(pcm);
        let mut destination = [0.0; 4];
        assert_eq!(
            engine.synthesize(&mut destination).unwrap(),
            ChunkSpeech {
                samples: 1,
                completed_record: false
            }
        );
        assert!(matches!(
            engine.synthesize(&mut destination),
            Err(ErrorEngineSpeech::Disconnected)
        ));
    }

    #[test]
    fn budget_bounds_queue_discard_and_empty_destination_preserves_pcm() {
        let (mut engine, _commands, mut pcm) = scenario(4);
        engine.launch("uno", Priority::Enqueue).unwrap();
        pcm.transmit_message(block_segment(1, &[0.25, 0.5]))
            .unwrap();
        assert_eq!(engine.synthesize(&mut []).unwrap().samples, 0);
        assert!(engine.partial.is_some());
        engine.cancel().unwrap();
        pcm.transmit_message(block_segment(1, &[0.75])).unwrap();
        engine.budget = 1;
        let audio_chunk = engine.synthesize(&mut [0.0; 8]).unwrap();
        assert!(!audio_chunk.completed_record);
        assert!(matches!(engine.pcm.receive(), Reading::Element(_)));
    }

    #[test]
    fn exhaustion_neither_sends_nor_cancels() {
        let (mut engine, mut orders, _pcm) = scenario(4);
        engine.audit = u64::MAX - 1;
        assert!(matches!(
            engine.launch("uno", Priority::Interrupt),
            Err(ErrorEngineSpeech::IdentifiersExhausted)
        ));
        assert!(matches!(orders.receive(), Reading::Blank));
        assert_eq!(engine.last_entry, 0);
    }

    #[test]
    fn timeout_discards_only_announcement_and_keeps_control_and_next_send_alive() {
        let (mut engine, mut orders, mut pcm) = scenario(4);
        engine.launch("saturado", Priority::Enqueue).unwrap();
        let previous = receive_text(&mut orders);
        for _ in 0..16 {
            pcm.transmit_message(block_segment(previous.id, &[0.25]))
                .unwrap();
        }
        assert!(!send_pcm(
            &mut pcm,
            block_segment(previous.id, &[0.5]),
            (previous.id, previous.epoch),
            &engine.shared_value,
            Duration::ZERO
        ));
        engine
            .shared_value
            .processed
            .store(previous.id, Ordering::Release);
        assert_eq!(
            engine.shared_value.current_status.load(Ordering::Acquire),
            LIVE
        );
        assert!(engine.shared_value.error().is_none());
        assert!(matches!(
            engine.synthesize(&mut [9.0]),
            Err(ErrorEngineSpeech::AnnouncementDiscarded { id: 1 })
        ));
        engine.control().cut_off().unwrap();
        let submission = engine.adjust(SettingEspeak::tone(60).unwrap()).unwrap();
        engine.launch("siguiente", Priority::Enqueue).unwrap();
        let (received_message, setting) = receive_setting(&mut orders);
        assert!(apply_setting(received_message, setting, &engine.shared_value, |_| Ok(())).is_ok());
        assert!(engine.setting_applied(submission).unwrap());
        let following = receive_text(&mut orders);
        let mut destination = [9.0; 4];
        assert_eq!(engine.synthesize(&mut destination).unwrap().samples, 0);
        assert!(send_pcm(
            &mut pcm,
            MessageText::End(following.id, following.epoch),
            (following.id, following.epoch),
            &engine.shared_value,
            Duration::ZERO
        ));
        assert!(
            engine
                .synthesize(&mut destination)
                .unwrap()
                .completed_record
        );
    }

    #[test]
    fn backpressure_retries_same_complete_block() {
        let (mut producer, mut consumer) = create_ring(1).unwrap();
        producer
            .transmit_message(MessageText::End(1, epoch_initial()))
            .unwrap();
        let current_status = Shared::default();
        thread::scope(|context_extent| {
            let work = context_extent.spawn(|| {
                assert!(send_pcm(
                    &mut producer,
                    block_segment(2, &[0.25, -0.5, 1.0]),
                    (2, epoch_initial()),
                    &current_status,
                    Duration::from_secs(10)
                ));
            });
            // the place is made only once the block has found none
            let limit = Instant::now() + Duration::from_secs(5);
            while current_status.full_sends.load(Ordering::Acquire) == 0 {
                assert!(Instant::now() < limit, "the block was never refused");
                thread::yield_now();
            }
            assert!(matches!(
                consumer.receive(),
                Reading::Element(MessageText::End(1, _))
            ));
            current_status.consumed_values.store(1, Ordering::Release);
            work.thread().unpark();
            work.join().unwrap();
            let Reading::Element(MessageText::Pcm(block_segment)) = consumer.receive() else {
                panic!("falta bloque retenido");
            };
            assert_eq!(block_segment.id, 2);
            assert_eq!(block_segment.sequence_length, 3);
            assert_eq!(
                block_segment.samples[..3]
                    .iter()
                    .map(|input_value| input_value.to_bits())
                    .collect::<Vec<_>>(),
                [0.25_f32, -0.5, 1.0].map(f32::to_bits)
            );
        });
    }

    #[test]
    fn consecutive_discards_invalidate_partial_exactly_and_preserve_neighbors() {
        let (mut engine, mut orders, mut pcm) = scenario(4);
        for spoken_text in ["previo", "fallido", "otro fallido", "posterior"] {
            engine.launch(spoken_text, Priority::Enqueue).unwrap();
            let _ = receive_text(&mut orders);
        }
        pcm.transmit_message(block_segment(1, &[0.1])).unwrap();
        pcm.transmit_message(block_segment(2, &[0.2, 0.3])).unwrap();
        assert_eq!(engine.synthesize(&mut [0.0; 2]).unwrap().samples, 2);
        assert_eq!(engine.partial.as_ref().unwrap().id, 2);
        for _ in 0..16 {
            pcm.transmit_message(block_segment(3, &[0.5])).unwrap();
        }
        for id in [2, 3] {
            assert!(!send_pcm(
                &mut pcm,
                block_segment(id, &[0.5]),
                (id, epoch_initial()),
                &engine.shared_value,
                Duration::ZERO
            ));
        }
        engine.shared_value.processed.store(3, Ordering::Release);
        for id_expected in [2, 3] {
            assert!(matches!(engine.synthesize(&mut [0.0]),
                Err(ErrorEngineSpeech::AnnouncementDiscarded { id }) if id == id_expected));
        }
        let mut destination = [9.0; 8];
        assert_eq!(engine.synthesize(&mut destination).unwrap().samples, 0);
        assert!(
            destination
                .iter()
                .all(|demonstration| demonstration.to_bits() == 9.0_f32.to_bits())
        );
        pcm.transmit_message(block_segment(4, &[0.75])).unwrap();
        pcm.transmit_message(MessageText::End(4, epoch_initial()))
            .unwrap();
        assert!(
            engine
                .synthesize(&mut destination)
                .unwrap()
                .completed_record
        );
        assert_eq!(destination[0].to_bits(), 0.75_f32.to_bits());
    }

    #[test]
    fn discard_does_not_invalidate_previous_announcement_pcm() {
        let (mut engine, mut orders, mut pcm) = scenario(2);
        for spoken_text in ["previo", "fallido"] {
            engine.launch(spoken_text, Priority::Enqueue).unwrap();
            let _ = receive_text(&mut orders);
        }
        pcm.transmit_message(block_segment(1, &[0.25])).unwrap();
        for _ in 1..16 {
            pcm.transmit_message(block_segment(2, &[0.5])).unwrap();
        }
        assert!(!send_pcm(
            &mut pcm,
            block_segment(2, &[0.75]),
            (2, epoch_initial()),
            &engine.shared_value,
            Duration::ZERO
        ));
        engine.shared_value.processed.store(2, Ordering::Release);
        assert!(matches!(
            engine.synthesize(&mut [0.0]),
            Err(ErrorEngineSpeech::AnnouncementDiscarded { id: 2 })
        ));
        let mut destination = [9.0; 8];
        assert_eq!(engine.synthesize(&mut destination).unwrap().samples, 1);
        assert_eq!(destination[0].to_bits(), 0.25_f32.to_bits());
    }

    #[test]
    fn discard_capacity_rejects_until_the_worker_leaves_the_phrases() {
        let (mut engine, mut orders, _pcm) = scenario(1);
        engine.shared_value = Arc::new(Shared::capacity_limited(2).unwrap());
        for _ in 0..2 {
            engine.launch("cancelado", Priority::Enqueue).unwrap();
            receive_text(&mut orders);
            engine.cancel().unwrap();
        }
        // The worker still holds both phrases, so their audio may arrive later.
        let audit = engine.audit;
        assert!(matches!(
            engine.launch("no admitido", Priority::Interrupt),
            Err(ErrorEngineSpeech::QueueFull)
        ));
        assert_eq!(engine.last_entry, 2);
        assert_eq!(engine.audit, audit);
        assert_eq!(engine.shared_value.accepted.load(Ordering::Acquire), 2);
        engine.shared_value.processed.store(2, Ordering::Release);
        engine.launch("nuevo", Priority::Removal).unwrap();
        assert_eq!(receive_text(&mut orders).id, 3);
    }

    #[test]
    fn expired_cancellation_closes_and_blocks_stale_prefix_delivery() {
        let (mut engine, _commands, mut pcm) = scenario(4);
        engine.launch("uno", Priority::Enqueue).unwrap();
        pcm.transmit_message(block_segment(1, &[0.25, 0.5]))
            .unwrap();
        assert_eq!(engine.synthesize(&mut [0.0]).unwrap().samples, 1);
        engine.audit = u64::MAX - 1;
        assert!(matches!(
            engine.cancel(),
            Err(ErrorEngineSpeech::IdentifiersExhausted)
        ));
        assert!(engine.cutoff.stops(1));
        let mut destination = [9.0; 4];
        assert!(matches!(
            engine.synthesize(&mut destination),
            Err(ErrorEngineSpeech::Disconnected)
        ));
        assert!(
            destination
                .iter()
                .all(|input_value| input_value.to_bits() == 9.0_f32.to_bits())
        );
        assert!(matches!(
            engine.launch("dos", Priority::Enqueue),
            Err(ErrorEngineSpeech::Disconnected)
        ));
        engine.cancel().unwrap();
    }

    #[test]
    fn preserves_c_error_string_without_frontend_allocation() {
        let current_status = Shared::default();
        current_status
            .failure
            .set(ErrorEspeak::Frequency(-1))
            .unwrap();
        current_status
            .current_status
            .store(FAILURE_SYNTHESIS, Ordering::Release);
        let error = current_status.error().unwrap();
        let source_object = std::error::Error::source(&error).unwrap();
        let source_c = source_object.source().unwrap();
        assert!(matches!(
            source_c.downcast_ref::<ErrorEspeak>(),
            Some(ErrorEspeak::Frequency(-1))
        ));
    }

    #[test]
    fn incomplete_publish_separates_cutoff_from_preserved_audio() {
        let current_status = Arc::new(Shared::default());
        current_status.publish_value(
            &Cutoff {
                hasta: 1,
                preserve: 1,
            },
            2,
        );
        let (keep_going, following) = std::sync::mpsc::sync_channel(1);
        let (notify, outcome) = std::sync::mpsc::sync_channel(1);
        let reader = Arc::clone(&current_status);
        let threadlet = thread::spawn(move || {
            // Each step is a real read from another thread, ordered by channels.
            following.recv_timeout(Duration::from_secs(2)).unwrap();
            notify.send(reader.cancelled_request(1)).unwrap();
            following.recv_timeout(Duration::from_secs(2)).unwrap();
            notify.send(reader.cancelled_request(1)).unwrap();
        });
        // Publishing preserve=0 first with an odd revision must not combine it with the previous
        // cutoff; an incomplete decision is deferred, without a reader turn.
        current_status.audit.store(3, Ordering::SeqCst);
        current_status.preserve.store(0, Ordering::SeqCst);
        keep_going.send(()).unwrap();
        assert!(!outcome.recv_timeout(Duration::from_secs(2)).unwrap());
        current_status.hasta.store(2, Ordering::SeqCst);
        current_status.audit.store(4, Ordering::SeqCst);
        keep_going.send(()).unwrap();
        assert!(outcome.recv_timeout(Duration::from_secs(2)).unwrap());
        threadlet.join().unwrap();
    }

    #[test]
    fn cancelled_backpressure_is_not_treated_as_failure() {
        let (mut producer, _consumer) = create_ring(1).unwrap();
        producer
            .transmit_message(MessageText::End(1, epoch_initial()))
            .unwrap();
        let current_status = Shared::default();
        current_status.publish_value(
            &Cutoff {
                hasta: 2,
                preserve: 0,
            },
            2,
        );
        assert!(!send_pcm(
            &mut producer,
            block_segment(2, &[0.25]),
            (2, epoch_initial()),
            &current_status,
            Duration::from_secs(2)
        ));
        assert!(current_status.error().is_none());
    }
    #[test]
    fn external_cutoff_discards_partial_queue_and_end_without_reviving() {
        let (mut engine, mut orders, mut pcm) = scenario(4);
        engine.launch("viejo", Priority::Enqueue).unwrap();
        pcm.transmit_message(block_segment(1, &[0.25, 0.5]))
            .unwrap();
        assert_eq!(engine.synthesize(&mut [0.0]).unwrap().samples, 1);
        let control = engine.control();
        control.cut_off().unwrap();
        pcm.transmit_message(block_segment(1, &[0.75])).unwrap();
        pcm.transmit_message(MessageText::End(1, epoch_initial()))
            .unwrap();
        let mut output_result = [9.0; 4];
        assert_eq!(engine.synthesize(&mut output_result).unwrap().samples, 0);
        assert_eq!(output_result, [9.0; 4]);
        assert_eq!(engine.last_end, 0);
        engine.launch("nuevo", Priority::Removal).unwrap();
        let old_item = receive_text(&mut orders);
        let new_instance = receive_text(&mut orders);
        assert!(!engine.shared_value.current_state(old_item.epoch));
        assert!(engine.shared_value.current_state(new_instance.epoch));
        engine.launch("reemplazo", Priority::Replace).unwrap();
        assert_eq!(engine.cutoff.preserve, new_instance.id);
    }

    #[test]
    fn stale_end_does_not_end_new_command_and_new_pcm_is_delivered() {
        let (mut engine, _commands, mut pcm) = scenario(4);
        engine.launch("viejo", Priority::Enqueue).unwrap();
        engine.control().cut_off().unwrap();
        engine.launch("nuevo", Priority::Removal).unwrap();
        pcm.transmit_message(MessageText::End(1, epoch_initial()))
            .unwrap();
        let mut output_result = [9.0; 4];
        let audio_chunk = engine.synthesize(&mut output_result).unwrap();
        assert_eq!(audio_chunk.samples, 0);
        assert!(!audio_chunk.completed_record);
        let epoch = engine.last_epoch.unwrap();
        let MessageText::Pcm(mut new_item) = block_segment(2, &[0.5, -0.25]) else {
            panic!("falta bloque pcm");
        };
        new_item.epoch = epoch;
        pcm.transmit_message(MessageText::Pcm(new_item)).unwrap();
        pcm.transmit_message(MessageText::End(2, epoch)).unwrap();
        let audio_chunk = engine.synthesize(&mut output_result).unwrap();
        assert_eq!(audio_chunk.samples, 2);
        assert!(audio_chunk.completed_record);
        assert_eq!(output_result, [0.5, -0.25, 9.0, 9.0]);
    }

    #[test]
    fn exhaustion_closes_all_and_clone_does_not_reactivate_after_drop() {
        let (mut engine, _commands, mut pcm) = scenario(4);
        engine.launch("viejo", Priority::Enqueue).unwrap();
        pcm.transmit_message(block_segment(1, &[0.25])).unwrap();
        let control = engine.control();
        assert_eq!(
            control.finish_progress(None),
            Err(ErrorControlSpeech::GenerationExhausted)
        );
        assert_eq!(
            control.cut_off(),
            Err(ErrorControlSpeech::GenerationExhausted)
        );
        assert!(matches!(
            engine.synthesize(&mut [0.0]),
            Err(ErrorEngineSpeech::GenerationExhausted)
        ));
        assert!(matches!(
            engine.launch("nuevo", Priority::Removal),
            Err(ErrorEngineSpeech::GenerationExhausted)
        ));
        drop(engine);
        assert_eq!(
            control.cut_off(),
            Err(ErrorControlSpeech::GenerationExhausted)
        );
        let (engine, _commands, _pcm) = scenario(1);
        let control = engine.control();
        drop(engine);
        assert_eq!(control.cut_off(), Err(ErrorControlSpeech::ClosedItem));
    }

    #[test]
    fn cutoff_from_other_thread_invalidates_admitted_marker() {
        let (mut engine, mut orders, _pcm) = scenario(2);
        engine.launch("anterior", Priority::Enqueue).unwrap();
        let order = receive_text(&mut orders);
        let control = engine.control();
        let barrier = std::sync::Barrier::new(2);
        thread::scope(|context_extent| {
            let task = context_extent.spawn(|| {
                barrier.wait();
                control.cut_off().unwrap();
            });
            barrier.wait();
            task.join().unwrap();
        });
        assert!(!engine.shared_value.current_state(order.epoch));
    }
    fn receive_setting(orders: &mut Consumer<Order>) -> (u64, SettingEspeak) {
        let Reading::Element(Order::Setting {
            submission,
            setting,
        }) = orders.receive()
        else {
            panic!("falta orden de ajuste");
        };
        (submission, setting)
    }

    #[test]
    fn settings_share_fifo_with_text_and_independent_sequences() {
        let (mut engine, mut orders, _pcm) = scenario(4);
        engine.launch("antes", Priority::Enqueue).unwrap();
        let setting = SettingEspeak::speed(200).unwrap();
        let first_entry = engine.adjust(setting).unwrap();
        engine.launch("despues", Priority::Enqueue).unwrap();
        let second_entry = engine.adjust(SettingEspeak::tone(60).unwrap()).unwrap();
        assert_eq!((first_entry, second_entry), (1, 2));
        assert_eq!(engine.last_entry, 2);
        assert!(!engine.setting_applied(first_entry).unwrap());
        assert!(!engine.setting_applied(second_entry).unwrap());
        assert_eq!(receive_text(&mut orders).id, 1);
        assert_eq!(receive_setting(&mut orders), (first_entry, setting));
        assert_eq!(receive_text(&mut orders).id, 2);
        assert_eq!(receive_setting(&mut orders).0, second_entry);
        assert!(matches!(orders.receive(), Reading::Blank));
    }

    #[test]
    fn full_queue_rejection_does_not_change_voice_cutoff_or_sequence() {
        let (mut engine, _commands, _pcm) = scenario(1);
        engine.launch("anterior", Priority::Enqueue).unwrap();
        let audit = engine.audit;
        assert!(matches!(
            engine.adjust(SettingEspeak::volume(80).unwrap()),
            Err(ErrorEngineSpeech::QueueFull)
        ));
        assert_eq!(engine.last_request_setting, 0);
        assert_eq!(engine.last_entry, 1);
        assert_eq!(engine.audit, audit);
        assert!(!engine.shared_value.cancelled_request(1));
        assert_eq!(engine.shared_value.accepted.load(Ordering::Acquire), 1);
        assert!(
            engine
                .shared_value
                .current_state(engine.last_epoch.unwrap())
        );
    }

    #[test]
    fn setting_survives_cutoff_and_commits_only_after_application() {
        let (mut engine, mut orders, _pcm) = scenario(2);
        engine.launch("anterior", Priority::Enqueue).unwrap();
        let submission = engine.adjust(SettingEspeak::tone(40).unwrap()).unwrap();
        engine.control().cut_off().unwrap();
        let spoken_text = receive_text(&mut orders);
        assert!(!engine.shared_value.current_state(spoken_text.epoch));
        let (received_message, setting) = receive_setting(&mut orders);
        assert_eq!(received_message, submission);
        assert!(
            apply_setting(received_message, setting, &engine.shared_value, |_| {
                assert!(!engine.setting_applied(submission).unwrap());
                Ok(())
            })
            .is_ok()
        );
        assert!(engine.setting_applied(submission).unwrap());
        engine.cancel().unwrap();
        assert!(engine.setting_applied(submission).unwrap());
    }

    #[test]
    fn failed_setting_is_not_confirmed_by_later_success() {
        let (mut engine, mut orders, _pcm) = scenario(2);
        let unsuccessful_attempt = engine.adjust(SettingEspeak::tone(61).unwrap()).unwrap();
        let (received_message, setting) = receive_setting(&mut orders);
        assert!(
            apply_setting(received_message, setting, &engine.shared_value, |_| {
                Err(ErrorEspeak::State {
                    operation: "tono",
                    current_status: 22,
                })
            })
            .is_err()
        );
        engine
            .shared_value
            .setting(unsuccessful_attempt)
            .current_status
            .store(SETTING_FAILED, Ordering::Release);
        let good = engine.adjust(SettingEspeak::tone(62).unwrap()).unwrap();
        let (received_message, setting) = receive_setting(&mut orders);
        apply_setting(received_message, setting, &engine.shared_value, |_| Ok(())).unwrap();
        assert!(engine.setting_applied(good).unwrap());
        assert!(matches!(engine.setting_applied(unsuccessful_attempt),
            Err(ErrorEngineSpeech::SettingFailed { submission }) if submission == unsuccessful_attempt));
        assert!(engine.shared_value.error().is_none());
    }

    #[test]
    fn announcement_causes_replace_discard_without_hiding_prior_timeout() {
        let (mut engine, mut orders, mut pcm) = scenario(3);
        for spoken_text in ["timeout", "error c", "siguiente"] {
            engine.launch(spoken_text, Priority::Enqueue).unwrap();
            let _ = receive_text(&mut orders);
        }
        let (mut send_failure, failures) = create_ring(6).unwrap();
        engine.failures = failures;
        for id in [1, 2] {
            engine
                .shared_value
                .discard_notice(id)
                .store(id, Ordering::Release);
        }
        publish_failure(
            &mut send_failure,
            FailureOrder::Announcement {
                id: 2,
                source_object: ErrorEspeak::State {
                    operation: "sintetizar",
                    current_status: 0x1000_10ff,
                },
            },
            &engine.shared_value,
        );
        engine.shared_value.processed.store(2, Ordering::Release);
        pcm.transmit_message(block_segment(2, &[0.25])).unwrap();
        pcm.transmit_message(block_segment(3, &[0.75])).unwrap();
        pcm.transmit_message(MessageText::End(3, epoch_initial()))
            .unwrap();
        assert!(matches!(
            engine.synthesize(&mut [0.0]),
            Err(ErrorEngineSpeech::AnnouncementDiscarded { id: 1 })
        ));
        assert!(matches!(
            engine.synthesize(&mut [0.0]),
            Err(ErrorEngineSpeech::AnnouncementFailed {
                id: 2,
                source_object: ErrorEspeak::State {
                    current_status: 0x1000_10ff,
                    ..
                }
            })
        ));
        let mut destination = [0.0; 8];
        let audio_chunk = engine.synthesize(&mut destination).unwrap();
        assert!(audio_chunk.completed_record);
        assert_eq!(audio_chunk.samples, 1);
        assert_eq!(destination[0].to_bits(), 0.75_f32.to_bits());
    }

    #[test]
    fn failed_setting_retains_cause_until_notice_then_reuses_window() {
        let (mut engine, mut orders, _pcm) = scenario(1);
        engine.shared_value = Arc::new(Shared::capacity_limited(1).unwrap());
        let (mut send_failure, failures) = create_ring(2).unwrap();
        engine.failures = failures;
        let setting = SettingEspeak::tone(61).unwrap();
        let submission = engine.adjust(setting).unwrap();
        let _ = receive_setting(&mut orders);
        engine
            .shared_value
            .setting(submission)
            .current_status
            .store(SETTING_FAILED, Ordering::Release);
        publish_failure(
            &mut send_failure,
            FailureOrder::Setting {
                submission,
                source_object: ErrorEspeak::State {
                    operation: "tono",
                    current_status: 22,
                },
            },
            &engine.shared_value,
        );
        assert!(matches!(
            engine.adjust(setting),
            Err(ErrorEngineSpeech::QueueFull)
        ));
        assert_eq!(engine.last_request_setting, submission);
        assert!(matches!(
            engine.synthesize(&mut []),
            Err(ErrorEngineSpeech::FailureSetting {
                submission: 1,
                source_object: ErrorEspeak::State {
                    current_status: 22,
                    ..
                }
            })
        ));
        engine.adjust(setting).unwrap();
        assert!(matches!(
            engine.setting_applied(submission),
            Err(ErrorEngineSpeech::RequestSettingInvalidates)
        ));
    }

    #[test]
    fn terminal_recovery_preserves_valid_prefix_without_discard_notice() {
        let (mut engine, mut orders, mut pcm) = scenario(2);
        for spoken_text in ["previo valido", "fallido"] {
            engine.launch(spoken_text, Priority::Enqueue).unwrap();
            let _ = receive_text(&mut orders);
        }
        pcm.transmit_message(block_segment(1, &[0.25, 0.5]))
            .unwrap();
        pcm.transmit_message(block_segment(2, &[0.75])).unwrap();
        engine
            .shared_value
            .discard_notice(2)
            .store(2, Ordering::Release);
        engine.shared_value.terminal_id.store(2, Ordering::Release);
        engine.shared_value.fail_operation(ErrorEspeak::Recovery {
            origin_state: Box::new(ErrorEspeak::State {
                operation: "sintetizar",
                current_status: 0x1000_04ff,
            }),
            recovery: Box::new(ErrorEspeak::State {
                operation: "restablecer.salida",
                current_status: 12,
            }),
        });
        engine.shared_value.processed.store(2, Ordering::Release);
        let mut destination = [9.0; 8];
        assert_eq!(
            engine.synthesize(&mut destination).unwrap(),
            ChunkSpeech {
                samples: 2,
                completed_record: false
            }
        );
        assert_eq!(
            destination[..3]
                .iter()
                .map(|input_value| input_value.to_bits())
                .collect::<Vec<_>>(),
            [0.25_f32, 0.5, 9.0].map(f32::to_bits)
        );
        for _ in 0..2 {
            let error = engine.synthesize(&mut destination).unwrap_err();
            let source_object = std::error::Error::source(&error).unwrap().source().unwrap();
            assert!(matches!(
                source_object.downcast_ref::<ErrorEspeak>(),
                Some(ErrorEspeak::Recovery { .. })
            ));
        }
        assert_eq!(
            engine.last_discard_notified, 0,
            "la invalidación terminal no produce además un descarte transitorio"
        );
    }

    #[test]
    fn terminal_state_does_not_hide_prior_setting_failure_or_timeout() {
        let (mut engine, mut orders, mut pcm) = scenario(3);
        let (mut send_failure, failures) = create_ring(6).unwrap();
        engine.failures = failures;
        let submission = engine.adjust(SettingEspeak::tone(61).unwrap()).unwrap();
        let _ = receive_setting(&mut orders);
        engine
            .shared_value
            .setting(submission)
            .current_status
            .store(SETTING_FAILED, Ordering::Release);
        publish_failure(
            &mut send_failure,
            FailureOrder::Setting {
                submission,
                source_object: ErrorEspeak::State {
                    operation: "tono",
                    current_status: 22,
                },
            },
            &engine.shared_value,
        );
        for spoken_text in ["timeout previo", "motor terminal"] {
            engine.launch(spoken_text, Priority::Enqueue).unwrap();
            let _ = receive_text(&mut orders);
        }
        for id in [1, 2] {
            engine
                .shared_value
                .discard_notice(id)
                .store(id, Ordering::Release);
        }
        pcm.transmit_message(block_segment(2, &[0.75])).unwrap();
        engine.shared_value.terminal_id.store(2, Ordering::Release);
        engine.shared_value.fail_operation(ErrorEspeak::Recovery {
            origin_state: Box::new(ErrorEspeak::State {
                operation: "sintetizar",
                current_status: 0x1000_04ff,
            }),
            recovery: Box::new(ErrorEspeak::State {
                operation: "restablecer.salida",
                current_status: 12,
            }),
        });
        engine.shared_value.processed.store(2, Ordering::Release);
        let mut destination = [9.0; 8];
        assert!(matches!(
            engine.synthesize(&mut destination),
            Err(ErrorEngineSpeech::FailureSetting {
                submission: 1,
                source_object: ErrorEspeak::State {
                    operation: "tono",
                    current_status: 22
                }
            })
        ));
        assert!(matches!(
            engine.synthesize(&mut destination),
            Err(ErrorEngineSpeech::AnnouncementDiscarded { id: 1 })
        ));
        for _ in 0..2 {
            assert!(matches!(
                engine.synthesize(&mut destination),
                Err(ErrorEngineSpeech::Synthesis(_))
            ));
        }
        assert_eq!(engine.last_discard_notified, 1);
        assert!(
            destination
                .iter()
                .all(|input_value| input_value.to_bits() == 9.0_f32.to_bits())
        );
    }

    #[test]
    fn recovery_failure_preserves_origin_and_recovery_source() {
        let current_status = Shared::default();
        current_status.fail_operation(ErrorEspeak::Recovery {
            origin_state: Box::new(ErrorEspeak::State {
                operation: "sintetizar",
                current_status: 0x1000_04ff,
            }),
            recovery: Box::new(ErrorEspeak::State {
                operation: "restablecer.salida",
                current_status: 12,
            }),
        });
        let error = current_status.error().unwrap();
        let source_object = std::error::Error::source(&error).unwrap().source().unwrap();
        let Some(ErrorEspeak::Recovery {
            origin_state,
            recovery,
        }) = source_object.downcast_ref::<ErrorEspeak>()
        else {
            panic!("se perdieron las causas del restablecimiento");
        };
        assert!(matches!(
            **origin_state,
            ErrorEspeak::State {
                current_status: 0x1000_04ff,
                ..
            }
        ));
        assert!(matches!(
            **recovery,
            ErrorEspeak::State {
                current_status: 12,
                ..
            }
        ));
        assert_eq!(
            source_object.source().unwrap().to_string(),
            "espeak: restablecer.salida: estado 12"
        );
    }

    #[test]
    fn settings_window_keeps_pending_id_and_reports_old_id() {
        let (mut engine, mut orders, _pcm) = scenario(1);
        engine.shared_value = Arc::new(Shared::capacity_limited(1).unwrap());
        let first_entry = engine.adjust(SettingEspeak::tone(50).unwrap()).unwrap();
        let (received_message, setting) = receive_setting(&mut orders);
        assert!(matches!(
            engine.adjust(setting),
            Err(ErrorEngineSpeech::QueueFull)
        ));
        assert_eq!(engine.last_request_setting, first_entry);
        apply_setting(received_message, setting, &engine.shared_value, |_| Ok(())).unwrap();
        engine.adjust(setting).unwrap();
        assert!(matches!(
            engine.setting_applied(first_entry),
            Err(ErrorEngineSpeech::RequestSettingInvalidates)
        ));
    }

    #[test]
    fn exhausted_or_rejected_request_does_not_mutate_state() {
        let (mut engine, mut orders, _pcm) = scenario(1);
        for submission in [0, 1] {
            assert!(matches!(
                engine.setting_applied(submission),
                Err(ErrorEngineSpeech::RequestSettingInvalidates)
            ));
        }
        engine.last_request_setting = u64::MAX;
        assert!(matches!(
            engine.adjust(SettingEspeak::tone(50).unwrap()),
            Err(ErrorEngineSpeech::IdentifiersExhausted)
        ));
        assert_eq!(engine.last_request_setting, u64::MAX);
        assert_eq!(engine.last_entry, 0);
        assert!(engine.shared_value.error().is_none());
        assert!(matches!(orders.receive(), Reading::Blank));
    }

    #[test]
    fn key_and_text_share_queue_id_epoch_and_cutoff() {
        let (mut engine, mut orders, _pcm) = scenario(3);
        engine.launch("texto", Priority::Enqueue).unwrap();
        engine.start_key("Return", Priority::Enqueue).unwrap();
        let spoken_text = receive_text(&mut orders);
        let key_button = receive_text(&mut orders);
        assert_eq!((spoken_text.id, key_button.id), (1, 2));
        assert_eq!(spoken_text.operation_mode, ModeSynthesis::TextContent);
        assert_eq!(key_button.operation_mode, ModeSynthesis::Key);
        assert_eq!(
            &key_button.spoken_text.bytes[..key_button.spoken_text.sequence_length],
            b"Return"
        );
        assert_eq!(spoken_text.epoch, key_button.epoch);
        engine.control().cut_off().unwrap();
        assert!(!engine.shared_value.current_state(spoken_text.epoch));
        assert!(!engine.shared_value.current_state(key_button.epoch));
        engine.start_key("a", Priority::Removal).unwrap();
        let new_instance = receive_text(&mut orders);
        assert_eq!(new_instance.id, 3);
        assert_eq!(new_instance.operation_mode, ModeSynthesis::Key);
        assert!(engine.shared_value.current_state(new_instance.epoch));
    }

    #[test]
    fn invalid_or_unbufferable_key_does_not_change_previous_announcement() {
        let (mut engine, _commands, _pcm) = scenario(1);
        engine.launch("anterior", Priority::Enqueue).unwrap();
        assert!(matches!(
            engine.start_key("", Priority::Interrupt),
            Err(ErrorEngineSpeech::NameKeyEmpty)
        ));
        assert!(matches!(
            engine.start_key("a\0b", Priority::Interrupt),
            Err(ErrorEngineSpeech::TextWithNul)
        ));
        assert!(matches!(
            engine.start_key(&"a".repeat(4097), Priority::Interrupt),
            Err(ErrorEngineSpeech::TextLong)
        ));
        assert!(matches!(
            engine.start_key("a", Priority::Removal),
            Err(ErrorEngineSpeech::Busy)
        ));
        assert!(matches!(
            engine.start_key("a", Priority::Interrupt),
            Err(ErrorEngineSpeech::QueueFull)
        ));
        assert_eq!(engine.last_entry, 1);
        assert_eq!(engine.shared_value.accepted.load(Ordering::Acquire), 1);
        assert!(!engine.shared_value.cancelled_request(1));
    }

    #[test]
    fn interrupt_key_publishes_same_cutoff_and_end_as_text() {
        let (mut engine, mut orders, mut pcm) = scenario(2);
        engine.launch("anterior", Priority::Enqueue).unwrap();
        engine.start_key("a", Priority::Interrupt).unwrap();
        assert!(engine.shared_value.cancelled_request(1));
        assert!(!engine.shared_value.cancelled_request(2));
        assert_eq!(
            receive_text(&mut orders).operation_mode,
            ModeSynthesis::TextContent
        );
        let key_button = receive_text(&mut orders);
        pcm.transmit_message(MessageText::End(key_button.id, key_button.epoch))
            .unwrap();
        assert!(engine.synthesize(&mut []).unwrap().completed_record);
    }
    fn receive_phonemes(orders: &mut Consumer<Order>) -> Arc<RequestPhonemes> {
        let Reading::Element(Order::Phonemes(submission)) = orders.receive() else {
            panic!("falta solicitud de fonemas");
        };
        submission
    }

    #[test]
    fn rejected_phonemes_leave_ids_and_voice_policy_unchanged() {
        let (mut engine, mut orders, _pcm) = scenario(1);
        engine.launch("voz previa", Priority::Enqueue).unwrap();
        let previous = (
            engine.last_entry,
            engine.audit,
            engine.shared_value.accepted.load(Ordering::Acquire),
        );
        let deadline = Instant::now() + Duration::from_secs(60);
        assert!(matches!(
            engine.request_phonemes("hola", deadline),
            Err(ErrorPhonemes::QueueFull)
        ));
        assert_eq!(engine.last_id_phonemes, 0);
        assert!(engine.phoneme_pending.is_none());
        let _ = receive_text(&mut orders);
        assert!(matches!(
            engine.request_phonemes("nul\0", deadline),
            Err(ErrorPhonemes::TextWithNul)
        ));
        let id = engine.request_phonemes("hola", deadline).unwrap();
        assert_eq!(id.input_value(), 1);
        assert!(matches!(
            engine.request_phonemes("otra", deadline),
            Err(ErrorPhonemes::Busy)
        ));
        assert_eq!(
            (
                engine.last_entry,
                engine.audit,
                engine.shared_value.accepted.load(Ordering::Acquire)
            ),
            previous
        );
    }

    #[test]
    fn daniela_ipa_shares_queue_id_and_cancellation() {
        let (mut engine, mut orders, _pcm) = scenario(2);
        let deadline = Instant::now() + Duration::from_secs(60);
        let id = request_ipa_daniela(&mut engine, "Sí.", deadline).unwrap();
        let submission = receive_phonemes(&mut orders);
        assert_eq!(submission.operation_mode, ModePhonemes::Daniela);
        assert!(matches!(
            engine.request_phonemes("otra", deadline),
            Err(ErrorPhonemes::Busy)
        ));
        engine.cancel_phonemes(id).unwrap();
        assert!(matches!(
            engine.collect_phonemes(id, &mut []),
            Err(ErrorPhonemes::CancelledItem)
        ));
        let following = engine.request_phonemes("otra", deadline).unwrap();
        assert_ne!(id, following);
        assert_eq!(
            receive_phonemes(&mut orders).operation_mode,
            ModePhonemes::Original
        );
    }

    #[test]
    fn collecting_cancellation_does_not_publish_or_touch_new_late_reply() {
        let (mut engine, mut orders, _pcm) = scenario(2);
        let deadline = Instant::now() + Duration::from_secs(60);
        let previous = engine.request_phonemes("anterior", deadline).unwrap();
        let submission = receive_phonemes(&mut orders);
        assert!(matches!(
            engine.collect_phonemes(previous, &mut []),
            Ok(StatePhonemes::Pending)
        ));
        engine.cancel_phonemes(previous).unwrap();
        assert!(matches!(
            engine.collect_phonemes(previous, &mut []),
            Err(ErrorPhonemes::CancelledItem)
        ));
        assert!(
            submission.outcome.get().is_none(),
            "solo el trabajador publica"
        );
        let new_instance = engine.request_phonemes("nueva", deadline).unwrap();
        submission.complete(Err(crate::phonemes::ErrorTerminalPhonemes::CancelledItem));
        assert!(matches!(
            engine.collect_phonemes(new_instance, &mut []),
            Ok(StatePhonemes::Pending)
        ));
        assert!(matches!(
            engine.cancel_phonemes(previous),
            Err(ErrorPhonemes::IdInvalid)
        ));
    }

    #[test]
    fn small_phoneme_buffer_preserves_result_until_cutoff() {
        let (mut engine, mut orders, _pcm) = scenario(1);
        let id = engine
            .request_phonemes("hola", Instant::now() + Duration::from_secs(60))
            .unwrap();
        let submission = receive_phonemes(&mut orders);
        let mut project_data = crate::phonemes::DataPhonemes {
            bytes: [0; crate::phonemes::CAPACITY_PHONEMES],
            sequence_length: 3,
        };
        project_data.bytes[..3].copy_from_slice(b"ipa");
        submission.complete(Ok(project_data));
        let mut small_object = [9; 2];
        assert!(matches!(
            engine.collect_phonemes(id, &mut small_object),
            Err(ErrorPhonemes::BufferSmall { required_items: 3 })
        ));
        assert_eq!(small_object, [9; 2]);
        engine.control().cut_off().unwrap();
        let mut sufficient = [9; 3];
        assert!(matches!(
            engine.collect_phonemes(id, &mut sufficient),
            Err(ErrorPhonemes::CancelledItem)
        ));
        assert_eq!(sufficient, [9; 3]);
        assert!(engine.phoneme_pending.is_none());
    }

    #[test]
    fn exhausted_phoneme_id_and_disconnect_reject_without_pending_entry() {
        let (mut engine, orders, _pcm) = scenario(1);
        engine.last_id_phonemes = u64::MAX;
        let deadline = Instant::now() + Duration::from_secs(60);
        assert!(matches!(
            engine.request_phonemes("hola", deadline),
            Err(ErrorPhonemes::IdExhausted)
        ));
        engine.last_id_phonemes = 0;
        drop(orders);
        assert!(matches!(
            engine.request_phonemes("hola", deadline),
            Err(ErrorPhonemes::Disconnected)
        ));
        assert_eq!(engine.last_id_phonemes, 0);
        assert!(engine.phoneme_pending.is_none());
    }

    #[test]
    fn complete_spelling_uses_one_slot_and_id() {
        let (mut engine, mut orders, _pcm) = scenario(1);
        start_spelling(
            &mut engine,
            &"a".repeat(4096),
            Priority::Enqueue,
            domain::SpellingMode::Ordinary,
        )
        .unwrap();
        assert_eq!(engine.last_entry, 1);
        let order = receive_text(&mut orders);
        assert_eq!(order.id, 1);
        assert_eq!(order.spoken_text.sequence_length, 4096);
        assert_eq!(
            order.operation_mode,
            ModeSynthesis::Spelling(domain::SpellingMode::Ordinary)
        );
        assert_eq!(order.epoch, engine.shared_value.epoch.current_item());
        assert!(matches!(orders.receive(), Reading::Blank));
    }

    #[test]
    fn rejected_spelling_does_not_cut_previous_command() {
        let (mut engine, _commands, _pcm) = scenario(1);
        engine.launch("anterior", Priority::Enqueue).unwrap();
        for spoken_text in ["a\0b", &"a".repeat(4097), "a"] {
            assert!(
                start_spelling(
                    &mut engine,
                    spoken_text,
                    Priority::Interrupt,
                    domain::SpellingMode::Ordinary
                )
                .is_err()
            );
            assert_eq!(engine.last_entry, 1);
            assert_eq!(engine.shared_value.accepted.load(Ordering::Acquire), 1);
            assert!(!engine.shared_value.cancelled_request(1));
        }
    }
    fn admit_spelling_ordinary(engine: &mut Espeak, spoken_text: &str, precedence: Priority) {
        start_spelling(
            engine,
            spoken_text,
            precedence,
            domain::SpellingMode::Ordinary,
        )
        .unwrap();
    }

    #[test]
    fn replace_keeps_active_spelling_id_and_discards_pending_pcm() {
        let (mut engine, mut orders, mut pcm) = scenario(3);
        engine.launch("activo", Priority::Enqueue).unwrap();
        engine.start_key("Return", Priority::Enqueue).unwrap();
        admit_spelling_ordinary(&mut engine, "abc", Priority::Replace);
        assert_eq!(engine.shared_value.accepted.load(Ordering::Acquire), 3);
        assert!(!engine.shared_value.cancelled_request(1));
        assert!(engine.shared_value.cancelled_request(2));
        assert!(!engine.shared_value.cancelled_request(3));
        check_commands_spelling(&mut orders, engine.shared_value.epoch.current_item());
        pcm.transmit_message(block_segment(1, &[0.1])).unwrap();
        pcm.transmit_message(block_segment(2, &[0.2])).unwrap();
        pcm.transmit_message(block_segment(3, &[0.3])).unwrap();
        pcm.transmit_message(MessageText::End(3, epoch_initial()))
            .unwrap();
        let mut samples = [9.0; 3];
        let audio_chunk = engine.synthesize(&mut samples).unwrap();
        assert_eq!(
            audio_chunk,
            ChunkSpeech {
                samples: 2,
                completed_record: true
            }
        );
        assert_eq!(
            samples.map(f32::to_bits),
            [0.1_f32, 0.3, 9.0].map(f32::to_bits)
        );
    }

    #[test]
    fn spelling_interrupt_cuts_active_pending_and_partial_with_new_id() {
        let (mut engine, mut orders, mut pcm) = scenario(3);
        engine.launch("activo", Priority::Enqueue).unwrap();
        pcm.transmit_message(block_segment(1, &[0.1, 0.2])).unwrap();
        assert_eq!(engine.synthesize(&mut [0.0]).unwrap().samples, 1);
        engine.start_key("Return", Priority::Enqueue).unwrap();
        admit_spelling_ordinary(&mut engine, "abc", Priority::Interrupt);
        assert_eq!(engine.shared_value.accepted.load(Ordering::Acquire), 3);
        assert!(engine.shared_value.cancelled_request(1));
        assert!(engine.shared_value.cancelled_request(2));
        assert!(!engine.shared_value.cancelled_request(3));
        check_commands_spelling(&mut orders, engine.shared_value.epoch.current_item());
        pcm.transmit_message(block_segment(1, &[0.4])).unwrap();
        pcm.transmit_message(block_segment(2, &[0.5])).unwrap();
        pcm.transmit_message(block_segment(3, &[0.75])).unwrap();
        pcm.transmit_message(MessageText::End(3, epoch_initial()))
            .unwrap();
        let mut samples = [9.0; 2];
        let audio_chunk = engine.synthesize(&mut samples).unwrap();
        assert_eq!(
            audio_chunk,
            ChunkSpeech {
                samples: 1,
                completed_record: true
            }
        );
        assert_eq!(samples.map(f32::to_bits), [0.75_f32, 9.0].map(f32::to_bits));
    }
    fn check_commands_spelling(orders: &mut Consumer<Order>, epoch: MarkGeneration) {
        for id in 1..=3 {
            let order = receive_text(orders);
            assert_eq!((order.id, order.epoch), (id, epoch));
            if id == 3 {
                assert_eq!(
                    order.operation_mode,
                    ModeSynthesis::Spelling(domain::SpellingMode::Ordinary)
                );
                assert_eq!(
                    &order.spoken_text.bytes[..order.spoken_text.sequence_length],
                    b"abc"
                );
            }
        }
        assert!(matches!(orders.receive(), Reading::Blank));
    }
}
