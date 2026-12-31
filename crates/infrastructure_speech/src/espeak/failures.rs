//! The failures of the worker, and how each one is told once.

use std::sync::atomic::Ordering;

use concurrency::{Producer, Reading};
use ffi_espeak::ErrorEspeak;

use super::{ErrorEngineSpeech, Espeak, FAILURE_PROTOCOL, FailureOrder, Shared};

impl Espeak {
    // Two bounded scans per call; the source arrives through another ring because pcm may be full.
    // The cause notice replaces the discard of the same id.
    pub(super) fn collect_discard(&mut self) -> Option<ErrorEngineSpeech> {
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

    pub(super) fn collect_failure_announcement(&mut self, id: u64) -> ErrorEngineSpeech {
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

// A single attempt for engine states; keeps both causes if it fails.
pub(super) fn recover_failure(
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

pub(super) fn publish_failure(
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
