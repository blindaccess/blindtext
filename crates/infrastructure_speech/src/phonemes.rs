//! Asynchronous phonemization requests, outside the real-time path.

use std::ffi::{CStr, FromBytesWithNulError};

use crate::text_controls::blank_controls;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use ffi_espeak::ErrorEspeak;
use thiserror::Error;

pub(crate) const CAPACITY_PHONEMES: usize = 16_384;
pub(crate) const LIMIT_TEXT: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IdPhonemes(u64);

impl IdPhonemes {
    pub(crate) const fn new(input_value: u64) -> Self {
        Self(input_value)
    }

    pub(crate) const fn input_value(self) -> u64 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatePhonemes {
    Pending,
    Ready { sequence_length: usize },
}

#[derive(Debug, Error)]
pub enum ErrorPhonemes {
    #[error("voz.fonemas_ocupado")]
    Busy,
    #[error("voz.fonemas_id_invalido")]
    IdInvalid,
    #[error("voz.fonemas_id_agotado")]
    IdExhausted,
    #[error("voz.texto_largo")]
    TextLong,
    #[error("voz.texto_con_nul")]
    TextWithNul,
    #[error("voz.fonemas_plazo_vencido")]
    DeadlineExpired,
    #[error("voz.fonemas_cola_llena")]
    QueueFull,
    #[error("voz.fonemas_desconectado")]
    Disconnected,
    #[error("voz.fonemas_buffer_pequeno: se requieren {required_items} bytes")]
    BufferSmall { required_items: usize },
    #[error("voz.fonemas_cancelada")]
    CancelledItem,
    #[error("voz.fonemas_vencida")]
    Expired,
    #[error("voz.fonemizacion")]
    Espeak(#[source] FailurePhonemes),
}

#[derive(Debug)]
pub struct FailurePhonemes(std::sync::Arc<ErrorEspeak>);

impl FailurePhonemes {
    /// Whether the phonemes had no room, and a shorter text may have it.
    pub(crate) fn is_too_long(&self) -> bool {
        matches!(*self.0, ErrorEspeak::DestinationPhonemesInsufficient)
    }
}

impl std::fmt::Display for FailurePhonemes {
    fn fmt(&self, output_result: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output_result.write_str("voz.fonemizacion")
    }
}

impl std::error::Error for FailurePhonemes {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.0.as_ref())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ErrorValidationText {
    Long,
    Nul,
}

/// Inline UTF-8 text with a final NUL, shared by voice and phoneme orders.
#[derive(Debug, Clone)]
pub(crate) struct TextValidated {
    pub(crate) bytes: [u8; LIMIT_TEXT + 1],
    pub(crate) sequence_length: usize,
}

impl TextValidated {
    pub(crate) fn new(spoken_text: &str) -> Result<Self, ErrorValidationText> {
        if spoken_text.len() > LIMIT_TEXT {
            return Err(ErrorValidationText::Long);
        }
        if spoken_text.as_bytes().contains(&0) {
            return Err(ErrorValidationText::Nul);
        }
        let mut validated = Self {
            bytes: [0; LIMIT_TEXT + 1],
            sequence_length: spoken_text.len(),
        };
        let contents = &mut validated.bytes[..spoken_text.len()];
        contents.copy_from_slice(spoken_text.as_bytes());
        blank_controls(contents);
        Ok(validated)
    }

    pub(crate) fn cstr(&self) -> Result<&CStr, FromBytesWithNulError> {
        CStr::from_bytes_with_nul(&self.bytes[..=self.sequence_length])
    }
}

#[derive(Debug)]
pub(crate) struct DataPhonemes {
    pub(crate) bytes: [u8; CAPACITY_PHONEMES],
    pub(crate) sequence_length: usize,
}

#[derive(Debug)]
pub(crate) enum ErrorTerminalPhonemes {
    CancelledItem,
    Expired,
    Disconnected,
    Espeak(std::sync::Arc<ErrorEspeak>),
}

impl ErrorTerminalPhonemes {
    pub(crate) fn publicly_available(&self) -> ErrorPhonemes {
        match self {
            Self::CancelledItem => ErrorPhonemes::CancelledItem,
            Self::Expired => ErrorPhonemes::Expired,
            Self::Disconnected => ErrorPhonemes::Disconnected,
            Self::Espeak(error) => {
                ErrorPhonemes::Espeak(FailurePhonemes(std::sync::Arc::clone(error)))
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModePhonemes {
    Original,
    Daniela,
}

#[derive(Debug)]
pub(crate) struct RequestPhonemes {
    pub(crate) id: IdPhonemes,
    pub(crate) operation_mode: ModePhonemes,
    pub(crate) spoken_text: TextValidated,
    pub(crate) deadline: Instant,
    pub(crate) cancel: AtomicBool,
    pub(crate) epoch: concurrency::MarkGeneration,
    pub(crate) outcome: OnceLock<Result<DataPhonemes, ErrorTerminalPhonemes>>,
}

impl RequestPhonemes {
    #[cfg(test)]
    pub(crate) fn new(
        id: IdPhonemes,
        spoken_text: TextValidated,
        deadline: Instant,
        epoch: concurrency::MarkGeneration,
    ) -> Self {
        Self::with_mode(id, spoken_text, deadline, epoch, ModePhonemes::Original)
    }

    pub(crate) fn with_mode(
        id: IdPhonemes,
        spoken_text: TextValidated,
        deadline: Instant,
        epoch: concurrency::MarkGeneration,
        operation_mode: ModePhonemes,
    ) -> Self {
        Self {
            id,
            operation_mode,
            spoken_text,
            deadline,
            cancel: AtomicBool::new(false),
            epoch,
            outcome: OnceLock::new(),
        }
    }

    pub(crate) fn terminal(
        &self,
        currently: Instant,
        close_out: bool,
        epoch_current: bool,
    ) -> Option<ErrorTerminalPhonemes> {
        if close_out {
            Some(ErrorTerminalPhonemes::Disconnected)
        } else if currently >= self.deadline {
            Some(ErrorTerminalPhonemes::Expired)
        } else if self.cancel.load(Ordering::Acquire) || !epoch_current {
            Some(ErrorTerminalPhonemes::CancelledItem)
        } else {
            None
        }
    }

    pub(crate) fn complete(&self, outcome: Result<DataPhonemes, ErrorTerminalPhonemes>) {
        let _ = self.outcome.set(outcome);
    }
}

/// Runs a request with an injectable backend; only the worker should call it.
pub(crate) fn process_phonemes_with(
    submission: &RequestPhonemes,
    close_out: impl Fn() -> bool,
    epoch_current: impl Fn() -> bool,
    execute: impl FnOnce(&CStr, &mut [u8], &mut dyn FnMut() -> bool) -> Result<usize, ErrorEspeak>,
) {
    let terminal = || submission.terminal(Instant::now(), close_out(), epoch_current());
    if let Some(error) = terminal() {
        submission.complete(Err(error));
        return;
    }
    let Ok(spoken_text) = submission.spoken_text.cstr() else {
        submission.complete(Err(ErrorTerminalPhonemes::Espeak(std::sync::Arc::new(
            ErrorEspeak::PhonemesInvalid,
        ))));
        return;
    };
    let mut project_data = DataPhonemes {
        bytes: [0; CAPACITY_PHONEMES],
        sequence_length: 0,
    };
    let mut keep_going = || terminal().is_none();
    match execute(spoken_text, &mut project_data.bytes, &mut keep_going) {
        Ok(sequence_length) if sequence_length <= project_data.bytes.len() => {
            if let Some(error) = terminal() {
                submission.complete(Err(error));
            } else {
                project_data.sequence_length = sequence_length;
                submission.complete(Ok(project_data));
            }
        }
        Ok(_) => submission.complete(Err(ErrorTerminalPhonemes::Espeak(std::sync::Arc::new(
            ErrorEspeak::PhonemesInvalid,
        )))),
        Err(ErrorEspeak::PhonemizationCancelled) => {
            submission.complete(Err(
                terminal().unwrap_or(ErrorTerminalPhonemes::CancelledItem)
            ));
        }
        Err(error) => {
            if let Some(error_terminal) = terminal() {
                submission.complete(Err(error_terminal));
            } else {
                submission.complete(Err(ErrorTerminalPhonemes::Espeak(std::sync::Arc::new(
                    error,
                ))));
            }
        }
    }
}

/// Publishes the result first, then notifies the consumer, even on terminal error.
pub(crate) fn process_and_notify(
    submission: &RequestPhonemes,
    close_out: impl Fn() -> bool,
    epoch_current: impl Fn() -> bool,
    execute: impl FnOnce(&CStr, &mut [u8], &mut dyn FnMut() -> bool) -> Result<usize, ErrorEspeak>,
    notify: impl FnOnce(),
) {
    process_phonemes_with(submission, close_out, epoch_current, execute);
    notify();
}

pub(crate) fn copy_result(
    outcome: Option<&Result<DataPhonemes, ErrorTerminalPhonemes>>,
    destination: &mut [u8],
) -> Result<StatePhonemes, ErrorPhonemes> {
    match outcome {
        None => Ok(StatePhonemes::Pending),
        Some(Err(error)) => Err(error.publicly_available()),
        Some(Ok(project_data)) if destination.len() < project_data.sequence_length => {
            Err(ErrorPhonemes::BufferSmall {
                required_items: project_data.sequence_length,
            })
        }
        Some(Ok(project_data)) => {
            destination[..project_data.sequence_length]
                .copy_from_slice(&project_data.bytes[..project_data.sequence_length]);
            Ok(StatePhonemes::Ready {
                sequence_length: project_data.sequence_length,
            })
        }
    }
}

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]
    use super::{
        CAPACITY_PHONEMES, DataPhonemes, ErrorEspeak, ErrorTerminalPhonemes, IdPhonemes,
        RequestPhonemes, TextValidated, copy_result, process_phonemes_with,
    };
    use concurrency::CounterGeneration;
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    fn submission(deadline: Instant) -> RequestPhonemes {
        RequestPhonemes::new(
            IdPhonemes::new(1),
            TextValidated::new("hola").unwrap(),
            deadline,
            CounterGeneration::new().current_item(),
        )
    }

    #[test]
    fn injectable_helper_delivers_data_and_accepts_empty_text() {
        let normal = submission(Instant::now() + Duration::from_secs(1));
        process_phonemes_with(
            &normal,
            || false,
            || true,
            |spoken_text, destination, keep_going| {
                assert_eq!(spoken_text.to_bytes(), b"hola");
                assert!(keep_going());
                destination[..2].copy_from_slice(b"hO");
                Ok(2)
            },
        );
        let Some(Ok(project_data)) = normal.outcome.get() else {
            panic!("falta resultado");
        };
        assert_eq!(&project_data.bytes[..project_data.sequence_length], b"hO");

        let empties = RequestPhonemes::new(
            IdPhonemes::new(2),
            TextValidated::new("").unwrap(),
            Instant::now() + Duration::from_secs(1),
            CounterGeneration::new().current_item(),
        );
        process_phonemes_with(&empties, || false, || true, |_, _, _| Ok(0));
        assert!(
            matches!(empties.outcome.get(), Some(Ok(project_data)) if project_data.sequence_length == 0)
        );
    }

    #[test]
    fn helper_reports_cancellation_expiry_and_disconnect_without_backend() {
        let cancelled_item = submission(Instant::now() + Duration::from_secs(1));
        cancelled_item.cancel.store(true, Ordering::Release);
        process_phonemes_with(
            &cancelled_item,
            || false,
            || true,
            |_, _, _| panic!("no ejecutar"),
        );
        assert!(matches!(
            cancelled_item.outcome.get(),
            Some(Err(ErrorTerminalPhonemes::CancelledItem))
        ));

        let expired_deadline = submission(Instant::now());
        process_phonemes_with(
            &expired_deadline,
            || false,
            || true,
            |_, _, _| panic!("no ejecutar"),
        );
        assert!(matches!(
            expired_deadline.outcome.get(),
            Some(Err(ErrorTerminalPhonemes::Expired))
        ));

        let closed_state = submission(Instant::now() + Duration::from_secs(1));
        process_phonemes_with(
            &closed_state,
            || true,
            || true,
            |_, _, _| panic!("no ejecutar"),
        );
        assert!(matches!(
            closed_state.outcome.get(),
            Some(Err(ErrorTerminalPhonemes::Disconnected))
        ));
    }

    #[test]
    fn cancellation_stops_backend_and_espeak_errors_avoid_global_state() {
        let cancel_during = submission(Instant::now() + Duration::from_secs(1));
        process_phonemes_with(
            &cancel_during,
            || false,
            || true,
            |_, _, keep_going| {
                cancel_during.cancel.store(true, Ordering::Release);
                assert!(!keep_going());
                Err(ErrorEspeak::PhonemizationCancelled)
            },
        );
        assert!(matches!(
            cancel_during.outcome.get(),
            Some(Err(ErrorTerminalPhonemes::CancelledItem))
        ));

        let failure = submission(Instant::now() + Duration::from_secs(1));
        process_phonemes_with(
            &failure,
            || false,
            || true,
            |_, _, _| Err(ErrorEspeak::PhonemesInvalid),
        );
        assert!(matches!(
            failure.outcome.get(),
            Some(Err(ErrorTerminalPhonemes::Espeak(_)))
        ));
    }

    #[test]
    fn notifies_after_success_and_terminal_publication() {
        for cancelled_item in [false, true] {
            let current_item = submission(Instant::now() + Duration::from_secs(1));
            current_item.cancel.store(cancelled_item, Ordering::Release);
            let alerts = std::cell::Cell::new(0);
            super::process_and_notify(
                &current_item,
                || false,
                || true,
                |_, _, _| Ok(0),
                || {
                    assert!(current_item.outcome.get().is_some());
                    alerts.set(alerts.get() + 1);
                },
            );
            assert_eq!(alerts.get(), 1);
        }
    }

    #[test]
    fn small_buffer_allows_retry_without_consuming_result() {
        let submission = submission(Instant::now() + Duration::from_secs(1));
        let mut bytes = [0; CAPACITY_PHONEMES];
        bytes[..3].copy_from_slice(b"f o");
        submission
            .outcome
            .set(Ok(DataPhonemes {
                bytes,
                sequence_length: 3,
            }))
            .unwrap();
        let mut small_object = [9; 2];
        assert!(matches!(
            copy_result(submission.outcome.get(), &mut small_object),
            Err(super::ErrorPhonemes::BufferSmall { required_items: 3 })
        ));
        let mut large = [0; 4];
        assert!(matches!(
            copy_result(submission.outcome.get(), &mut large),
            Ok(super::StatePhonemes::Ready { sequence_length: 3 })
        ));
        assert_eq!(&large[..3], b"f o");
    }
}
