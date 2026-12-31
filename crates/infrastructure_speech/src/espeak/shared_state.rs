//! What the front end and the worker share: the orders, the blocks, the cut and the results.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use concurrency::{CounterGeneration, ErrorCreationRing, MarkGeneration};
use ffi_espeak::{ErrorEspeak, SettingEspeak};

use super::{ErrorEngineSpeech, FailureSynthesis, consumer, hours};
use crate::phonemes::{ErrorValidationText, RequestPhonemes, TextValidated};

pub(super) const SIZE_BLOCK: usize = 256;
pub(super) const LIVE: u8 = 0;
pub(super) const FAILURE_SYNTHESIS: u8 = 2;
pub(super) const CLOSED: u8 = 3;
pub(super) const FAILURE_PROTOCOL: u8 = 4;

// Inline text: all the capacity is reserved when the queue is created, never per order.
#[allow(clippy::large_enum_variant)]
pub(super) enum Order {
    TextContent(OrderText),
    Phonemes(Arc<RequestPhonemes>),
    Setting {
        submission: u64,
        setting: SettingEspeak,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ModeSynthesis {
    TextContent,
    Key,
    Spelling(domain::SpellingMode),
}

pub(super) struct OrderText {
    pub(super) operation_mode: ModeSynthesis,
    pub(super) id: u64,
    pub(super) epoch: MarkGeneration,
    pub(super) spoken_text: TextValidated,
}

impl OrderText {
    pub(super) fn new(
        id: u64,
        spoken_text: &str,
        epoch: MarkGeneration,
        operation_mode: ModeSynthesis,
    ) -> Result<Self, ErrorEngineSpeech> {
        if operation_mode == ModeSynthesis::Key && spoken_text.is_empty() {
            return Err(ErrorEngineSpeech::NameKeyEmpty);
        }
        let contents_value = TextValidated::new(spoken_text).map_err(error_validation_text)?;
        let order = Self {
            operation_mode,
            id,
            epoch,
            spoken_text: contents_value,
        };
        Ok(order)
    }
}

pub(super) fn error_validation_text(error: ErrorValidationText) -> ErrorEngineSpeech {
    match error {
        ErrorValidationText::Long => ErrorEngineSpeech::TextLong,
        ErrorValidationText::Nul => ErrorEngineSpeech::TextWithNul,
    }
}

#[derive(Clone, Debug)]
pub(super) struct ProcessingBlock {
    pub(super) id: u64,
    pub(super) epoch: MarkGeneration,
    pub(super) samples: [f32; SIZE_BLOCK],
    pub(super) sequence_length: usize,
}

// Inline PCM: reserving one box per block would break the fast-path contract.
#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
pub(super) enum MessageText {
    Pcm(ProcessingBlock),
    End(u64, MarkGeneration),
}

#[derive(Default)]
pub(super) struct Cutoff {
    pub(super) until: u64,
    pub(super) preserve: u64,
}

impl Cutoff {
    pub(super) fn stops(&self, id: u64) -> bool {
        id != 0 && id <= self.until && id != self.preserve
    }
}

// The id is published after enqueuing and the pending state. The worker does not touch the slot
// until it acquires that id; a pending slot is never recycled.
#[derive(Default)]
pub(super) struct ResultSetting {
    pub(super) id: AtomicU64,
    pub(super) current_status: AtomicU8,
}
pub(super) const SETTING_PENDING: u8 = 0;
pub(super) const SETTING_APPLIED: u8 = 1;
pub(super) const SETTING_FAILED: u8 = 2;

#[derive(Debug)]
pub(super) enum FailureOrder {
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
pub(super) struct Shared {
    /// Blocks that found no place, for the test of the retry.
    #[cfg(test)]
    pub(super) full_sends: std::sync::atomic::AtomicU32,
    pub(super) close_out: AtomicBool,
    pub(super) exhausted: AtomicBool,
    pub(super) epoch: CounterGeneration,
    pub(super) current_status: AtomicU8,
    pub(super) accepted: AtomicU64,
    pub(super) settings: Box<[ResultSetting]>,
    pub(super) setting_notified: AtomicU64,
    pub(super) audit: AtomicU64,
    pub(super) until: AtomicU64,
    pub(super) preserve: AtomicU64,
    pub(super) consumed_values: AtomicU64,
    pub(super) failure: Arc<OnceLock<ErrorEspeak>>,
    pub(super) processed: AtomicU64,
    pub(super) terminal_id: AtomicU64,
    pub(super) discarded_items: Box<[AtomicU64]>,
    pub(super) consumer: consumer::ConsumerWakeable,
    /// Zero for the worker's times; `None` in tests without an engine.
    pub(super) base: Option<Instant>,
    /// The fixed record of the worker's times per order.
    pub(super) hours: Box<[hours::HoursOrder]>,
    /// Accumulated audio counters of the worker.
    pub(super) metrics: hours::MetricsSpeech,
}

impl Shared {
    pub(super) fn capacity_limited(buffer_capacity: usize) -> Result<Self, ErrorEngineSpeech> {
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

    pub(super) fn discard_notice(&self, id: u64) -> &AtomicU64 {
        // Only as many non-recycled ids as preassigned slots are admitted.
        let item_index = usize::try_from(id % self.discarded_items.len() as u64).unwrap_or(0);
        &self.discarded_items[item_index]
    }

    pub(super) fn setting(&self, submission: u64) -> &ResultSetting {
        let item_index = usize::try_from(submission % self.settings.len() as u64).unwrap_or(0);
        &self.settings[item_index]
    }

    pub(super) fn discarded(&self, id: u64) -> bool {
        !self.discarded_items.is_empty() && self.discard_notice(id).load(Ordering::Acquire) == id
    }

    pub(super) fn current_state(&self, epoch: MarkGeneration) -> bool {
        !self.close_out.load(Ordering::Acquire)
            && !self.exhausted.load(Ordering::Acquire)
            && self.epoch.is_current_item(epoch)
            && !self.exhausted.load(Ordering::Acquire)
            && !self.close_out.load(Ordering::Acquire)
    }

    // Single-writer seqlock. An unstable read does not cancel; the next callback queries again. The
    // consumer uses its local copy, which is always coherent.
    pub(super) fn cancelled_request(&self, id: u64) -> bool {
        let before = self.audit.load(Ordering::SeqCst);
        if !before.is_multiple_of(2) {
            return false;
        }
        let cutoff = Cutoff {
            until: self.until.load(Ordering::SeqCst),
            preserve: self.preserve.load(Ordering::SeqCst),
        };
        let after = self.audit.load(Ordering::SeqCst);
        before == after && cutoff.stops(id)
    }

    pub(super) fn publish_value(&self, cutoff: &Cutoff, audit: u64) {
        self.audit.store(audit - 1, Ordering::SeqCst);
        self.preserve.store(cutoff.preserve, Ordering::SeqCst);
        self.until.store(cutoff.until, Ordering::SeqCst);
        self.audit.store(audit, Ordering::SeqCst);
    }

    pub(super) fn fail_operation(&self, error: ErrorEspeak) {
        let _ = self.failure.set(error);
        self.current_status
            .store(FAILURE_SYNTHESIS, Ordering::Release);
        self.consumer.wake();
    }

    pub(super) fn error(&self) -> Option<ErrorEngineSpeech> {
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
