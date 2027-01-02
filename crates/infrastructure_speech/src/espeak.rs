//! eSpeak pull adapter: spsc rings, with no audio output of its own.
//!
//! `PreparationEspeak::new` belongs to startup, before other threads, because of `LC_CTYPE`.
//! `make` reserves and waits for the worker's startup. `Drop` closes and joins: build and destroy
//! only outside the real-time path. start, cancel and read pcm do not call C, do not reserve and do
//! not wait. Phonemes reserve outside real time; the preparation discards the PCM of the sentinel.
//! After adoption, C runs in `hilo_voz`; `unpark` only notifies. When the pcm deadline expires,
//! only that announcement is discarded. `synthesize` returns `AnuncioDescartado { id }` once per
//! discard, and can keep being queried. The notices and their invalidation use `orders +
//! pcm_blocks + 2` slots; admitting more announcements without draining pcm returns `ColaLlena`.
//! Each read scans those slots at most twice, in addition to its message budget. Request errors are
//! delivered through another ring of double capacity; a synthesis source replaces the discard
//! notice for the same id. The adjustments keep exact results in a window of equal size; a recycled
//! id is invalid. Their failures are notified once per pull.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::{JoinHandle, Thread};

use crate::phonemes::RequestPhonemes;
use application_layer::{ChunkSpeech, SpeechEngine};
#[cfg(test)]
use concurrency::create_ring;
use concurrency::{Consumer, ErrorSending, MarkGeneration, Producer, Reading};
use domain::Priority;

pub(super) mod cache;
mod configuration;
mod consumer;
mod control;
mod control_speech;
mod daniela_ipa;
mod delivery;
mod engine_error;
mod engine_start;
mod failures;
mod hours;
mod spelling;
mod synthesis_failure;
pub use daniela_ipa::request_ipa_daniela;
mod output_synthesis;
mod phoneme_requests;
mod places;
mod settings;
mod shared_state;
mod synthesis;
mod worker;
pub(crate) use engine_start::create_worker_rhvoice;
mod dump_data;
mod validity;

pub use configuration::ConfigurationEspeak;
pub use consumer::ErrorConsumerSpeech;
pub use control_speech::{ControlSpeech, ErrorControlSpeech};
use delivery::send_pcm;
pub use engine_error::ErrorEngineSpeech;
use failures::{publish_failure, recover_failure};
pub use hours::{
    blocks_of_speech, hours_speech, take_new_order, take_start_order, without_activity,
};
use settings::apply_setting;
use shared_state::{
    CLOSED, Cutoff, FAILURE_PROTOCOL, FailureOrder, LIVE, MessageText, ModeSynthesis, Order,
    OrderText, ProcessingBlock, SETTING_APPLIED, SETTING_FAILED, SETTING_PENDING, SIZE_BLOCK,
    Shared,
};
pub use spelling::start_spelling;
pub use synthesis_failure::FailureSynthesis;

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
        text: &str,
        precedence: Priority,
        operation_mode: ModeSynthesis,
    ) -> Result<(), ErrorEngineSpeech> {
        let id = self
            .last_entry
            .checked_add(1)
            .ok_or(ErrorEngineSpeech::IdentifiersExhausted)?;
        let epoch = self.shared_value.epoch.current();
        let order = Order::TextContent(OrderText::new(id, text, epoch, operation_mode)?);
        self.check_admission(id, precedence)?;
        let audit = self.next_review()?;
        let start_epoch = if self.last_epoch == Some(epoch) {
            self.start_epoch
        } else {
            id
        };
        self.orders
            .transmit_message(order)
            .map_err(|error| error_sending_order(&error))?;
        if let Some(preserve) = self.kept_by(precedence, start_epoch) {
            self.cutoff = Cutoff {
                until: self.last_entry,
                preserve,
            };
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
}

/// Why the drain of the ring stopped.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DrainEnd {
    /// The destination is full, or the budget was spent.
    Filled,
    Blank,
    Disconnected,
}

impl Espeak {
    /// Whether the engine lives and has room for one more announcement.
    fn check_admission(&mut self, id: u64, precedence: Priority) -> Result<(), ErrorEngineSpeech> {
        if let Some(error) = self.shared_value.error() {
            return Err(error);
        }
        if precedence == Priority::Removal && !self.without_activity() {
            return Err(ErrorEngineSpeech::Busy);
        }
        // Each discard keeps its id until no PCM of its own remains to consume.
        if self.place_for(id) {
            Ok(())
        } else {
            Err(ErrorEngineSpeech::QueueFull)
        }
    }

    /// The order that goes on sounding when a new one cuts the others; `None` if it cuts nothing.
    fn kept_by(&self, precedence: Priority, start_epoch: u64) -> Option<u64> {
        match precedence {
            Priority::Interrupt => Some(0),
            Priority::Replace => Some(self.next_to_sound(start_epoch)),
            Priority::Enqueue | Priority::Removal => None,
        }
    }

    /// Fixed budget: a producer that fills the ring does not lengthen the call.
    fn drain(&mut self, destination: &mut [f32]) -> (usize, DrainEnd) {
        let mut written_items = 0;
        for _ in 0..self.budget {
            if self.partial.is_some() {
                if !self.process_partial(destination, &mut written_items) {
                    break;
                }
                continue;
            }
            match self.take_message() {
                Reading::Element(()) => {}
                Reading::Blank => return (written_items, DrainEnd::Blank),
                Reading::Disconnected => return (written_items, DrainEnd::Disconnected),
            }
        }
        (written_items, DrainEnd::Filled)
    }

    /// Tells an error, after the samples that were already written if there are any.
    fn tell_after(
        &mut self,
        written_items: usize,
        error: ErrorEngineSpeech,
    ) -> Result<ChunkSpeech, ErrorEngineSpeech> {
        if written_items == 0 {
            return Err(error);
        }
        self.error_pending = Some(error);
        Ok(ChunkSpeech {
            samples: written_items,
            completed_record: false,
        })
    }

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

    fn launch(&mut self, text: &str, precedence: Priority) -> Result<(), Self::Error> {
        self.admit(text, precedence, ModeSynthesis::TextContent)
    }

    fn cancel(&mut self) -> Result<(), Self::Error> {
        // Idempotency also when the revisions are exhausted.
        if self.cutoff.until == self.last_entry && self.cutoff.preserve == 0 {
            return Ok(());
        }
        let audit = match self.next_review() {
            Ok(audit) => audit,
            Err(error) => {
                self.cutoff = Cutoff {
                    until: self.last_entry,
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
            until: self.last_entry,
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
        let (written_items, end) = self.drain(destination);
        if end == DrainEnd::Disconnected {
            // Acquiring the terminal before the second scan ensures that the earlier causes
            // published by the worker are observed.
            let terminal = self
                .shared_value
                .error()
                .unwrap_or(ErrorEngineSpeech::Disconnected);
            let error = self.collect_discard().unwrap_or(terminal);
            return self.tell_after(written_items, error);
        }
        let blank = end == DrainEnd::Blank;
        if blank {
            self.last_end = self.last_end.max(processed);
        }
        // An error after a prefix is deferred to the next call, with no data. Capturing the
        // terminal before scanning allows acquiring its causal boundary; the earlier notices are
        // delivered before the engine's failure.
        let terminal = self.shared_value.error();
        if let Some(error) = self.collect_discard().or(terminal) {
            return self.tell_after(written_items, error);
        }
        Ok(ChunkSpeech {
            samples: written_items,
            completed_record: blank && self.without_activity(),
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

#[cfg(test)]
#[allow(clippy::unwrap_used)] // the failures of the preparation have to fail the test.
mod test_suite {
    use std::thread;
    use std::time::{Duration, Instant};

    use concurrency::CounterGeneration;
    use ffi_espeak::{ErrorEspeak, SettingEspeak};

    use super::shared_state::FAILURE_SYNTHESIS;
    use super::*;
    use crate::phonemes::{ErrorPhonemes, ModePhonemes, StatePhonemes};

    // An engine failure that the restoration could not fix.
    fn failed_recovery() -> ErrorEspeak {
        ErrorEspeak::Recovery {
            origin_state: Box::new(ErrorEspeak::State {
                operation: "sintetizar",
                current_status: 0x1000_04ff,
            }),
            recovery: Box::new(ErrorEspeak::State {
                operation: "restablecer.salida",
                current_status: 12,
            }),
        }
    }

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
        CounterGeneration::new().current()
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
            OrderText::new(
                2,
                &"a".repeat(4096),
                epoch_initial(),
                ModeSynthesis::TextContent
            )
            .unwrap()
            .text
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

        // Three turns are enough to clean the partial block and take away two old ones.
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
        let shared = &engine.shared_value;
        shared.processed.store(previous.id, Ordering::Release);
        assert_eq!(shared.current_status.load(Ordering::Acquire), LIVE);
        assert!(shared.error().is_none());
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
                    .map(|sample| sample.to_bits())
                    .collect::<Vec<_>>(),
                [0.25_f32, -0.5, 1.0].map(f32::to_bits)
            );
        });
    }

    #[test]
    fn consecutive_discards_invalidate_partial_exactly_and_preserve_neighbors() {
        let (mut engine, mut orders, mut pcm) = scenario(4);
        for text in ["previo", "fallido", "otro fallido", "posterior"] {
            engine.launch(text, Priority::Enqueue).unwrap();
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
        for text in ["previo", "fallido"] {
            engine.launch(text, Priority::Enqueue).unwrap();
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
                .all(|sample| sample.to_bits() == 9.0_f32.to_bits())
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
                until: 1,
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
        current_status.until.store(2, Ordering::SeqCst);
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
                until: 2,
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
        // an order that was cut before is not even offered, so nobody waits for room
        assert_eq!(current_status.full_sends.load(Ordering::Acquire), 0);
    }

    // The cut that comes while the block waits for room ends the wait, long before its limit.
    #[test]
    fn a_cut_ends_the_wait_for_room() {
        let (mut producer, _consumer) = create_ring(1).unwrap();
        producer
            .transmit_message(MessageText::End(1, epoch_initial()))
            .unwrap();
        let current_status = Shared::default();
        let limit = Duration::from_secs(20);
        let start = Instant::now();
        thread::scope(|context_extent| {
            let work = context_extent.spawn(|| {
                let order = (2, epoch_initial());
                let block = block_segment(2, &[0.25]);
                send_pcm(&mut producer, block, order, &current_status, limit)
            });
            while current_status.full_sends.load(Ordering::Acquire) == 0 {
                assert!(start.elapsed() < limit, "the block was never refused");
                thread::yield_now();
            }
            let cut = Cutoff {
                until: 2,
                preserve: 0,
            };
            current_status.publish_value(&cut, 2);
            work.thread().unpark();
            assert!(!work.join().unwrap());
        });
        assert!(start.elapsed() < limit && current_status.error().is_none());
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

    // Let the worker process the next setting with an engine that refuses it and goes on well.
    fn refuse_setting(
        orders: &mut Consumer<Order>,
        send_failure: &mut Producer<FailureOrder>,
        shared: &Shared,
    ) {
        let refuse = |(): &mut (), _| {
            Err(ErrorEspeak::State {
                operation: "tono",
                current_status: 22,
            })
        };
        let request = receive_setting(orders);
        worker::process_setting(
            &mut (),
            (refuse, |(), error| Ok(error)),
            request,
            send_failure,
            shared,
        );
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
        let order = receive_text(&mut orders);
        assert!(!engine.shared_value.current_state(order.epoch));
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

    // Whoever reads the voice sleeps, and no phrase comes after the setting. It is still told.
    #[test]
    fn a_setting_wakes_who_waits_for_it() {
        let (mut engine, mut orders, _pcm) = scenario(2);
        let (mut send_failure, mut failures) = create_ring(2).unwrap();
        engine
            .register_consumer(std::thread::current())
            .expect("the only one");
        // the token of before would end the wait by itself
        std::thread::park_timeout(Duration::ZERO);
        engine.adjust(SettingEspeak::tone(61).unwrap()).unwrap();
        refuse_setting(&mut orders, &mut send_failure, &engine.shared_value);
        let start = Instant::now();
        std::thread::park_timeout(Duration::from_secs(20));
        assert!(start.elapsed() < Duration::from_secs(10));
        assert!(matches!(failures.receive(), Reading::Element(_)));
        assert!(matches!(failures.receive(), Reading::Blank));
        assert!(engine.shared_value.error().is_none());
    }

    #[test]
    fn failed_setting_is_not_confirmed_by_later_success() {
        let (mut engine, mut orders, _pcm) = scenario(2);
        let unsuccessful_attempt = engine.adjust(SettingEspeak::tone(61).unwrap()).unwrap();
        let (mut send_failure, mut failures) = create_ring(2).unwrap();
        refuse_setting(&mut orders, &mut send_failure, &engine.shared_value);
        // the cause is told once
        assert!(matches!(
            failures.receive(),
            Reading::Element(FailureOrder::Setting { submission, .. })
                if submission == unsuccessful_attempt
        ));
        assert!(matches!(failures.receive(), Reading::Blank));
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
        for text in ["timeout", "error c", "siguiente"] {
            engine.launch(text, Priority::Enqueue).unwrap();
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
        refuse_setting(&mut orders, &mut send_failure, &engine.shared_value);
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
        for text in ["previo valido", "fallido"] {
            engine.launch(text, Priority::Enqueue).unwrap();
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
        engine.shared_value.fail_operation(failed_recovery());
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
                .map(|sample| sample.to_bits())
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

    // A change of the tone that the engine refuses.
    fn fail_a_setting(
        engine: &mut Espeak,
        orders: &mut Consumer<Order>,
        send_failure: &mut Producer<FailureOrder>,
    ) {
        engine.adjust(SettingEspeak::tone(61).unwrap()).unwrap();
        refuse_setting(orders, send_failure, &engine.shared_value);
    }

    #[test]
    fn terminal_state_does_not_hide_prior_setting_failure_or_timeout() {
        let (mut engine, mut orders, mut pcm) = scenario(3);
        let (mut send_failure, failures) = create_ring(6).unwrap();
        engine.failures = failures;
        fail_a_setting(&mut engine, &mut orders, &mut send_failure);
        for text in ["timeout previo", "motor terminal"] {
            engine.launch(text, Priority::Enqueue).unwrap();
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
        engine.shared_value.fail_operation(failed_recovery());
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
                .all(|sample| sample.to_bits() == 9.0_f32.to_bits())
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
        let text_order = receive_text(&mut orders);
        let key_button = receive_text(&mut orders);
        assert_eq!((text_order.id, key_button.id), (1, 2));
        assert_eq!(text_order.operation_mode, ModeSynthesis::TextContent);
        assert_eq!(key_button.operation_mode, ModeSynthesis::Key);
        assert_eq!(
            &key_button.text.bytes[..key_button.text.sequence_length],
            b"Return"
        );
        assert_eq!(text_order.epoch, key_button.epoch);
        engine.control().cut_off().unwrap();
        assert!(!engine.shared_value.current_state(text_order.epoch));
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
        assert_eq!(id.number(), 1);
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
        assert_eq!(order.text.sequence_length, 4096);
        assert_eq!(
            order.operation_mode,
            ModeSynthesis::Spelling(domain::SpellingMode::Ordinary)
        );
        assert_eq!(order.epoch, engine.shared_value.epoch.current());
        assert!(matches!(orders.receive(), Reading::Blank));
    }

    #[test]
    fn rejected_spelling_does_not_cut_previous_command() {
        let (mut engine, _commands, _pcm) = scenario(1);
        engine.launch("anterior", Priority::Enqueue).unwrap();
        for text in ["a\0b", &"a".repeat(4097), "a"] {
            assert!(
                start_spelling(
                    &mut engine,
                    text,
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
    fn admit_spelling_ordinary(engine: &mut Espeak, text: &str, precedence: Priority) {
        start_spelling(engine, text, precedence, domain::SpellingMode::Ordinary).unwrap();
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
        check_commands_spelling(&mut orders, engine.shared_value.epoch.current());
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
        check_commands_spelling(&mut orders, engine.shared_value.epoch.current());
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
                assert_eq!(&order.text.bytes[..order.text.sequence_length], b"abc");
            }
        }
        assert!(matches!(orders.receive(), Reading::Blank));
    }
}
