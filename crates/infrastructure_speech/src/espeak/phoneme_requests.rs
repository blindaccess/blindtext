//! The phonemes that the worker computes between phrases.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use concurrency::ErrorSending;

use super::{Espeak, LIVE, Order};
use crate::phonemes::{
    ErrorPhonemes, ErrorValidationText, IdPhonemes, ModePhonemes, RequestPhonemes, StatePhonemes,
    TextValidated, copy_result,
};

impl Espeak {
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

    pub(super) fn request_phonemes_mode(
        &mut self,
        spoken_text: &str,
        deadline: Instant,
        operation_mode: ModePhonemes,
    ) -> Result<IdPhonemes, ErrorPhonemes> {
        if self.phoneme_pending.is_some() {
            return Err(ErrorPhonemes::Busy);
        }
        let contents_value = TextValidated::new(spoken_text).map_err(|error| match error {
            ErrorValidationText::Long => ErrorPhonemes::TextLong,
            ErrorValidationText::Nul => ErrorPhonemes::TextWithNul,
        })?;
        if deadline <= Instant::now() {
            return Err(ErrorPhonemes::DeadlineExpired);
        }
        if self.phonemes_closed() {
            return Err(ErrorPhonemes::Disconnected);
        }
        let id = IdPhonemes::new(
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
        let submission = Arc::clone(self.pending_with(id)?);
        if let Some(error) = self.withdraw_if_over(&submission) {
            return Err(error);
        }
        let outcome = copy_result(submission.outcome.get(), destination);
        if matches!(
            outcome,
            Ok(StatePhonemes::Pending) | Err(ErrorPhonemes::BufferSmall { .. })
        ) {
            return outcome;
        }
        if let Ok(StatePhonemes::Ready { sequence_length }) = outcome
            && let Some(error) = self.withdraw_if_over(&submission)
        {
            destination[..sequence_length].fill(0);
            return Err(error);
        }
        self.phoneme_pending = None;
        outcome
    }

    /// The pending request, if it is the one asked for.
    fn pending_with(&self, id: IdPhonemes) -> Result<&Arc<RequestPhonemes>, ErrorPhonemes> {
        self.phoneme_pending
            .as_ref()
            .filter(|submission| submission.id == id)
            .ok_or(ErrorPhonemes::IdInvalid)
    }

    /// Forgets the request if it expired, was cancelled or was cut, and says which.
    fn withdraw_if_over(&mut self, submission: &RequestPhonemes) -> Option<ErrorPhonemes> {
        let error = submission
            .terminal(
                Instant::now(),
                self.phonemes_closed(),
                self.shared_value.current_state(submission.epoch),
            )?
            .publicly_available();
        submission.cancel.store(true, Ordering::Release);
        self.phoneme_pending = None;
        Some(error)
    }

    /// Cancels cooperatively and wakes the thread that owns eSpeak.
    ///
    /// # Errors
    /// Returns `IdInvalid` if there is no longer a pending request with that id.
    pub fn cancel_phonemes(&mut self, id: IdPhonemes) -> Result<(), ErrorPhonemes> {
        self.pending_with(id)?.cancel.store(true, Ordering::Release);
        self.wake.unpark();
        Ok(())
    }

    pub(super) fn phonemes_closed(&self) -> bool {
        self.shared_value.close_out.load(Ordering::Acquire)
            || self.shared_value.exhausted.load(Ordering::Acquire)
            || self.shared_value.current_status.load(Ordering::Acquire) != LIVE
    }
}
