//! Keyboard monitor with an exclusive connection to the session bus.
//!
//! Open, close and drop belong to the control thread: they may allocate and wait. Authentication
//! and RPC have a total limit; launching the loop and its join use the current API, without
//! promising a hard deadline against the system scheduler. `next_event` does not wait or
//! allocate. Optional shortcuts are fixed on open. Reconfiguration is scheduled and attended
//! explicitly in control, without waiting for RPC. The getter only collects results; it does not
//! start sends or manage timers.

// Keeping inline change names allows full errors without allocating on input.
#![allow(clippy::result_large_err)]

mod close_out;
mod configuration;
mod control;
mod failures;
mod guard;
mod opening;
mod owner_names;
mod preparation;
mod received_key;
mod requests;
mod signals;

use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Weak};

use crate::update_response::ErrorUpdateShortcuts;
use concurrency::Consumer;
use control::ControlRecord;
use failures::FailureUpdateMonitor;
use guard::GuardCapture;
use infrastructure_dbus::{ClientLoop, ErrorLoop, ThreadLoop};
use signals::StateMonitor;

pub(crate) use close_out::close_socket;
pub use configuration::ConfigurationMonitor;
pub use control::{OperationControlKeyboard, StateControlKeyboard, StateShortcuts};
pub use failures::{
    ErrorMonitorKeyboard, ErrorReceptionMonitor, ErrorRemoteMonitor, ErrorShutdownMonitor,
};
pub use owner_names::{ChangeOwnerInline, NameUniqueInline};
pub(crate) use received_key::ReceivedKey;

/// Optional reception; the failed cut keeps the event within the result.
pub type ResultEventWithCutoff<V, A> =
    Result<Option<crate::EventWithCutoff<V, A>>, ErrorMonitorKeyboard>;

/// Exclusive connection and loop; drop waits for its own thread, outside input.
pub struct MonitorKeyboard {
    threadlet: Option<ThreadLoop>,
    client: ClientLoop,
    events: Consumer<ReceivedKey>,
    current_status: Arc<StateMonitor>,
    unsuccessful: bool,
    context: u64,
    close_out: Weak<UnixStream>,
    guard: Arc<GuardCapture>,
    control: ControlRecord,
}

impl MonitorKeyboard {
    fn fail_update(&mut self, failure: &ErrorUpdateShortcuts) -> ErrorMonitorKeyboard {
        if let Some(registration) = self.control.failure_update {
            return registration.error();
        }
        // The callback is the only writer; what it published stays.
        if let Some(registration) = self.current_status.error.get().copied() {
            return registration.error();
        }
        let registration = FailureUpdateMonitor::new(failure, || {
            // The only strong reference lives in the callback.
            self.close_out
                .upgrade()
                .map_or(Ok(()), |close_out| close_out.shutdown(Shutdown::Both))
        });
        self.control.failure_update = Some(registration);
        registration.error()
    }

    fn failure_of_sending(&mut self, source_object: ErrorLoop) -> ErrorMonitorKeyboard {
        match self.fail_update(&ErrorUpdateShortcuts::Sending) {
            ErrorMonitorKeyboard::Update { close_out, .. } => ErrorMonitorKeyboard::SendingUpdate {
                source_object,
                close_out,
            },
            other_item => other_item,
        }
    }

    pub(crate) fn check_reception(&mut self) -> Result<(), ErrorMonitorKeyboard> {
        if self.guard.expired_deadline() {
            return Err(self.guard.error_expiry());
        }
        // Once the local failure is observed, it keeps precedence even if a signal failure arrives.
        if let Some(registration) = self.control.failure_update {
            return Err(registration.error());
        }
        if let Some(registration) = self.current_status.error.get().copied() {
            let error = registration.failure;
            if !self.unsuccessful {
                self.unsuccessful = true;
                if let Some(threadlet) = &self.threadlet {
                    threadlet
                        .halt()
                        .map_err(|source_object| ErrorMonitorKeyboard::Stopping {
                            failure: error,
                            close_out: registration.close_out,
                            source_object,
                        })?;
                }
            }
            return Err(registration.error());
        }
        if self.unsuccessful {
            return Err(ErrorMonitorKeyboard::ClosedState);
        }
        Ok(())
    }

    /// Applies the cut immediately after removing the event, before interpreting it. Controls must
    /// be created and destroyed outside the input thread.
    /// # Errors
    /// Returns monitor errors; the cut error travels with the event and is not lost.
    pub fn next_event_with_cutoff<
        V: application_layer::CutoffImmediate,
        A: application_layer::CutoffImmediate,
    >(
        &mut self,
        policy: domain::PolicyCutoffKeyboard,
        voice: &V,
        audio: &A,
    ) -> ResultEventWithCutoff<V::Error, A::Error> {
        Ok(self.next_event()?.map(|input_event| {
            crate::input_cutoff::cut_per_event(input_event, policy, voice, audio)
        }))
    }

    /// Closes exclusively its own connection and waits for its worker in control.
    /// # Errors
    /// Returns the loop's or its thread's errors. It has no hard join deadline.
    pub fn shut(mut self) -> Result<(), ErrorMonitorKeyboard> {
        let outcome = self.threadlet.take().map_or(Ok(()), |threadlet| {
            threadlet
                .stop_and_wait()
                .map(drop)
                .map_err(ErrorMonitorKeyboard::ReaderLoop)
        });
        outcome?;
        if self.guard.expired_deadline() {
            return Err(self.guard.error_expiry());
        }
        Ok(())
    }
}

impl Drop for MonitorKeyboard {
    fn drop(&mut self) {
        // Dropping the loop thread wakes epoll and joins the thread. Never execute it in input.
        drop(self.threadlet.take());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::failures::{ErrorReceptionMonitor, ErrorRemoteMonitor, ErrorShutdownMonitor};

    use super::preparation::classify_error_watch;
    use super::requests::{error_remote, response_of_destination};
    use super::signals::{NAME_MANAGER, process_signal, process_signal_with_notice};
    use super::*;

    use crate::keyboard::{self, ErrorEventKeyboard};
    use crate::shortcuts::{MasksLock, Shortcuts};
    use crate::state_snapshot::ErrorCapacityShortcuts;
    use concurrency::{Reading, create_ring};
    use infrastructure_dbus::{
        DataFields, DirectoryPath, MessageText, MethodSignature, OrderBytes, WriterMessage,
    };
    use infrastructure_dbus::{Flags, StringValue, TypeMessage};

    use std::time::{Duration, Instant};

    #[test]
    fn short_api_rejects_excessive_expansion_before_connecting() {
        let outcome = MonitorKeyboard::open_with_shortcuts(
            "unix:path=/blindtext-no-existe.sock",
            ConfigurationMonitor::default(),
            Shortcuts::with_locks(
                &[],
                &[(0xffc1, 0); 116],
                MasksLock {
                    capital_letters: 0x20,
                    numeric: 0x10,
                },
            ),
            Instant::now() + Duration::from_secs(2),
        );
        assert!(matches!(
            outcome,
            Err(ErrorMonitorKeyboard::CapacityShortcuts(
                ErrorCapacityShortcuts::MessageExceeded {
                    bytes_required: 4128,
                    bytes_available: 4096,
                    keystrokes_emitted: 464,
                    bytes_destination: 255,
                }
            ))
        ));

        let modifiers = [0xFF63; 257];
        let exact = MonitorKeyboard::open_with_shortcuts_and_notice(
            "unix:path=/blindtext-no-existe.sock",
            ConfigurationMonitor::default(),
            Shortcuts::exact(&modifiers, &[]),
            Instant::now() + Duration::from_secs(2),
            || Ok(()),
        );
        assert!(matches!(
            exact,
            Err(ErrorMonitorKeyboard::CapacityShortcuts(
                ErrorCapacityShortcuts::CapacityExceeded {
                    amount_modifiers: 257,
                    amount_keystrokes: 0,
                    greatest: 256,
                }
            ))
        ));
    }

    #[test]
    fn storage_of_256_pairs_exact_and_of_locks_no_is_the_same_limit() {
        let length = format!(":1.{}", "a".repeat(252));
        assert!(
            MonitorKeyboard::prepare_shortcuts(
                &length,
                Shortcuts::exact(&[0xffe1; 256], &[(0xffc1, 0); 256])
            )
            .is_ok()
        );
        assert!(
            MonitorKeyboard::prepare_shortcuts(
                &length,
                Shortcuts::with_locks(&[0xffe1; 256], &[(0xffc1, 0); 256], MasksLock::default())
            )
            .is_ok()
        );
        assert!(matches!(
            MonitorKeyboard::prepare_shortcuts(&length, Shortcuts::exact(&[], &[(0xffc1, 0); 257])),
            Err(ErrorMonitorKeyboard::CapacityShortcuts(
                ErrorCapacityShortcuts::CapacityExceeded { .. }
            ))
        ));
    }

    fn signal_key(sender: &str, signature: &[u8], file_path: &str, member: &str) -> Vec<u8> {
        signal_change((sender, signature), file_path, member, false)
    }

    // Write a press or a release as the compositor sends it.
    fn signal_change(
        (sender, signature): (&str, &[u8]),
        file_path: &str,
        member: &str,
        released: bool,
    ) -> Vec<u8> {
        let mut buffer_data = [0_u8; 1024];
        let mut data_fields = DataFields::event_signal(
            DirectoryPath::new(file_path.as_bytes()).unwrap(),
            keyboard::INTERFACE_MONITOR_KEYBOARD,
            member,
            MethodSignature::new(signature).unwrap(),
        );
        data_fields.sender = Some(StringValue::of_text(sender));
        let mut correspondence =
            WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 31, &data_fields)
                .unwrap();
        if signature == b"buuuq" {
            correspondence
                .message_body()
                .write_boolean(released)
                .unwrap();
            correspondence.message_body().write_u32(0).unwrap();
            correspondence.message_body().write_u32(97).unwrap();
            correspondence.message_body().write_u32(97).unwrap();
            correspondence.message_body().write_u16(38).unwrap();
        }
        correspondence.complete().unwrap().to_vec()
    }

    fn asset_owner(object_name: &str, previous: &str, new_item: &str, sender: &str) -> Vec<u8> {
        let mut buffer_data = [0_u8; 1024];
        let mut data_fields = DataFields::event_signal(
            DirectoryPath::new(b"/org/freedesktop/DBus").unwrap(),
            "org.freedesktop.DBus",
            "NameOwnerChanged",
            MethodSignature::new(b"sss").unwrap(),
        );
        data_fields.sender = Some(StringValue::of_text(sender));
        let mut correspondence =
            WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 32, &data_fields)
                .unwrap();
        for input_value in [object_name, previous, new_item] {
            correspondence
                .message_body()
                .write_string(input_value)
                .unwrap();
        }
        correspondence.complete().unwrap().to_vec()
    }

    fn current_status() -> StateMonitor {
        let current_status = StateMonitor::default();
        current_status
            .asset_owner
            .set(NameUniqueInline::new(":1.42").unwrap())
            .unwrap();
        current_status
    }

    #[test]
    fn only_exact_sender_path_and_manager_member_deliver_event() {
        let current_status = current_status();
        let (mut transmit_message, mut receive) = create_ring(4).unwrap();
        for (sender, file_path, member) in [
            (":1.43", keyboard::PATH_MONITOR_KEYBOARD, "KeyEvent"),
            (NAME_MANAGER, keyboard::PATH_MONITOR_KEYBOARD, "KeyEvent"),
            (":1.42", "/otra", "KeyEvent"),
            (":1.42", keyboard::PATH_MONITOR_KEYBOARD, "Otra"),
        ] {
            let bytes = signal_key(sender, b"buuuq", file_path, member);
            process_signal(
                &MessageText::decode_message(&bytes).unwrap(),
                &current_status,
                &mut transmit_message,
                || Ok(()),
            );
        }
        assert!(matches!(receive.receive(), Reading::Blank));
        let bytes = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        process_signal(
            &MessageText::decode_message(&bytes).unwrap(),
            &current_status,
            &mut transmit_message,
            || Ok(()),
        );
        let Reading::Element(ReceivedKey {
            event: input_event, ..
        }) = receive.receive()
        else {
            panic!("teclado.test_evento_ausente");
        };
        assert_eq!(input_event.symbol, 97);
        assert_eq!(input_event.source_code, 38);
        assert!(current_status.error.get().is_none());
    }

    #[test]
    fn unpublished_target_does_not_adopt_signal_sender() {
        let current_status = StateMonitor::default();
        let (mut transmit_message, mut receive) = create_ring(1).unwrap();
        let bytes = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        process_signal(
            &MessageText::decode_message(&bytes).unwrap(),
            &current_status,
            &mut transmit_message,
            || Ok(()),
        );
        assert!(matches!(receive.receive(), Reading::Blank));
        assert!(current_status.asset_owner.get().is_none());
    }

    #[test]
    fn overflow_is_terminal_and_does_not_hide_release() {
        let path = keyboard::PATH_MONITOR_KEYBOARD;
        let key = |released| signal_change((":1.42", b"buuuq"), path, "KeyEvent", released);
        for released in [false, true] {
            let current_status = current_status();
            let (mut transmit_message, mut receive) = create_ring(1).unwrap();
            // the press takes the only place, and what comes after it has none
            let mut arrives = |bytes: Vec<u8>| {
                let correspondence = MessageText::decode_message(&bytes).unwrap();
                process_signal(
                    &correspondence,
                    &current_status,
                    &mut transmit_message,
                    || Ok(()),
                );
            };
            arrives(key(false));
            arrives(key(released));
            assert!(matches!(
                current_status
                    .error
                    .get()
                    .map(|registration| &registration.failure),
                Some(ErrorReceptionMonitor::Overflowed)
            ));
            let Reading::Element(first) = receive.receive() else {
                panic!("the press is missing");
            };
            assert!(!first.event.released_resource);
            // nothing enters any more, although there is room again
            arrives(key(released));
            assert!(!matches!(receive.receive(), Reading::Element(_)));
        }
    }

    #[test]
    fn closed_receiver_returns_explicit_error() {
        let current_status = current_status();
        let (mut transmit_message, receive) = create_ring(1).unwrap();
        drop(receive);
        let bytes = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        process_signal(
            &MessageText::decode_message(&bytes).unwrap(),
            &current_status,
            &mut transmit_message,
            || Ok(()),
        );
        assert!(matches!(
            current_status
                .error
                .get()
                .map(|registration| &registration.failure),
            Some(ErrorReceptionMonitor::ReceiverClosed)
        ));
    }

    #[test]
    fn malformed_target_signature_preserves_decoder_error() {
        let current_status = current_status();
        let (mut transmit_message, _receive) = create_ring(1).unwrap();
        let bytes = signal_key(":1.42", b"", keyboard::PATH_MONITOR_KEYBOARD, "KeyEvent");
        process_signal(
            &MessageText::decode_message(&bytes).unwrap(),
            &current_status,
            &mut transmit_message,
            || Ok(()),
        );
        let error = &current_status.error.get().unwrap().failure;
        assert!(matches!(
            error,
            ErrorReceptionMonitor::EventValue(ErrorEventKeyboard::SignatureInvalidates)
        ));
        assert!(
            std::error::Error::source(error)
                .unwrap()
                .is::<ErrorEventKeyboard>()
        );
    }

    #[test]
    fn authentic_manager_change_is_terminal_and_preserves_both_names() {
        let current_status = current_status();
        let (mut transmit_message, _receive) = create_ring(1).unwrap();
        for (object_name, sender) in [
            ("org.example.Otro", "org.freedesktop.DBus"),
            (NAME_MANAGER, ":1.99"),
        ] {
            let bytes = asset_owner(object_name, ":1.42", ":1.43", sender);
            process_signal(
                &MessageText::decode_message(&bytes).unwrap(),
                &current_status,
                &mut transmit_message,
                || Ok(()),
            );
            assert!(current_status.error.get().is_none());
        }
        let bytes = asset_owner(NAME_MANAGER, ":1.42", ":1.43", "org.freedesktop.DBus");
        process_signal(
            &MessageText::decode_message(&bytes).unwrap(),
            &current_status,
            &mut transmit_message,
            || Ok(()),
        );
        let Some(ErrorReceptionMonitor::ChangeOwner(change_event)) = current_status
            .error
            .get()
            .map(|registration| &registration.failure)
        else {
            panic!("teclado.test_cambio_ausente");
        };
        assert_eq!(change_event.previous.unwrap().spoken_text(), ":1.42");
        assert_eq!(change_event.new_item.unwrap().spoken_text(), ":1.43");
        assert_eq!(
            current_status.asset_owner.get().unwrap().spoken_text(),
            ":1.42"
        );
    }

    #[test]
    fn rejects_duplicate_and_oversized_names() {
        assert!(NameUniqueInline::new(NAME_MANAGER).is_err());
        assert!(NameUniqueInline::new("").is_err());
        assert!(NameUniqueInline::new(&format!(":1.{}", "a".repeat(255))).is_err());
    }

    #[test]
    fn remote_error_preserves_name_and_text_without_borrowing_buffer() {
        // Pure wire bytes; they are not compositor evidence.
        let object_name = "org.freedesktop.DBus.Error.NameHasNoOwner";
        let data_fields = DataFields {
            name_error: Some(StringValue::of_text(object_name)),
            serial_response: Some(17),
            signature: Some(MethodSignature::new(b"s").unwrap()),
            ..DataFields::default()
        };
        let mut buffer_data = [0_u8; 1024];
        let mut correspondence = WriterMessage::new(
            &mut buffer_data,
            OrderBytes::Small,
            (TypeMessage::Error, Flags::default()),
            18,
            &data_fields,
        )
        .unwrap();
        correspondence
            .message_body()
            .write_string("teclado.test_sin_owner")
            .unwrap();
        let bytes = correspondence.complete().unwrap();
        let ErrorMonitorKeyboard::ManagerAbsent(error) =
            error_remote(&MessageText::decode_message(bytes).unwrap()).unwrap()
        else {
            panic!("teclado.test_clasificacion_remota");
        };
        assert_eq!(error.object_name, object_name);
        assert_eq!(error.spoken_text.as_deref(), Some("teclado.test_sin_owner"));
    }

    #[test]
    fn socket_failure_closes_before_consumer_checks_state() {
        use std::io::Read;
        use std::os::fd::AsFd;
        use std::time::Duration;

        let current_status = current_status();
        let (mut transmit_message, _receive) = create_ring(1).unwrap();
        let (connection, mut peer) = UnixStream::pair().unwrap();
        let close_out = UnixStream::from(connection.as_fd().try_clone_to_owned().unwrap());
        peer.set_read_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        let bytes = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        let unexpected = || panic!("teclado.test_cierre_inesperado");
        process_signal(
            &correspondence,
            &current_status,
            &mut transmit_message,
            unexpected,
        );
        // The consumer stays stopped and the ring remains full.
        process_signal(
            &correspondence,
            &current_status,
            &mut transmit_message,
            || {
                assert!(current_status.error.get().is_none());
                close_out.shutdown(Shutdown::Both)
            },
        );
        assert_eq!(peer.read(&mut [0_u8; 1]).unwrap(), 0);
        // The original stays alive: EOF comes from shutdown, not from the fd's last drop.
        std::hint::black_box(&connection);
        let failure = current_status.error.get().unwrap();
        let is_overflow = matches!(failure.failure, ErrorReceptionMonitor::Overflowed);
        assert!(is_overflow && failure.close_out.is_none());
        process_signal(
            &correspondence,
            &current_status,
            &mut transmit_message,
            unexpected,
        );
    }

    #[test]
    fn shutdown_failure_preserves_receive_errno_kind_and_source() {
        let current_status = current_status();
        let (mut transmit_message, receive) = create_ring(1).unwrap();
        drop(receive);
        let bytes = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        process_signal(
            &MessageText::decode_message(&bytes).unwrap(),
            &current_status,
            &mut transmit_message,
            || Err(std::io::Error::from_raw_os_error(9)),
        );
        let error = current_status.error.get().copied().unwrap().error();
        let ErrorMonitorKeyboard::ReceptionANDShutdown { failure, close_out } = &error else {
            panic!("teclado.test_fallo_cierre_ausente");
        };
        assert!(matches!(failure, ErrorReceptionMonitor::ReceiverClosed));
        assert_eq!(close_out.errno, Some(9));
        assert_eq!(
            close_out.class_kind,
            std::io::Error::from_raw_os_error(9).kind()
        );
        assert!(matches!(
            std::error::Error::source(&error)
                .unwrap()
                .downcast_ref::<ErrorReceptionMonitor>(),
            Some(ErrorReceptionMonitor::ReceiverClosed)
        ));
    }

    #[test]
    fn notice_observes_event_after_publication_on_same_thread() {
        let current_status = current_status();
        let (mut transmit_message, mut receive) = create_ring(1).unwrap();
        let bytes = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        let calls = std::cell::Cell::new(0);
        process_signal_with_notice(
            &MessageText::decode_message(&bytes).unwrap(),
            &current_status,
            &mut transmit_message,
            || panic!("teclado.test_cierre_sin_fallo"),
            &mut || {
                // Both ends belong to this test thread; it does not steal from the real consumer.
                let Reading::Element(ReceivedKey {
                    event: input_event, ..
                }) = receive.receive()
                else {
                    panic!("teclado.test_aviso_antes_del_evento");
                };
                assert_eq!(input_event.symbol, 97);
                assert_eq!(input_event.source_code, 38);
                calls.set(calls.get() + 1);
                Ok(())
            },
        );
        assert_eq!(calls.get(), 1);
        assert!(current_status.error.get().is_none());
    }

    #[test]
    fn empty_notice_preserves_delivery_and_reports_ignored_signals() {
        let current_status = current_status();
        let (mut transmit_message, mut receive) = create_ring(1).unwrap();
        let valid_state = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        process_signal_with_notice(
            &MessageText::decode_message(&valid_state).unwrap(),
            &current_status,
            &mut transmit_message,
            || panic!("teclado.test_cierre_sin_fallo"),
            &mut || Ok(()),
        );
        assert!(matches!(receive.receive(), Reading::Element(_)));
        let ignored = signal_key(
            ":1.43",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        let notified = std::cell::Cell::new(false);
        process_signal_with_notice(
            &MessageText::decode_message(&ignored).unwrap(),
            &current_status,
            &mut transmit_message,
            || panic!("teclado.test_cierre_sin_fallo"),
            &mut || {
                notified.set(true);
                Ok(())
            },
        );
        assert!(notified.get());
        assert!(matches!(receive.receive(), Reading::Blank));
        assert!(current_status.error.get().is_none());
    }

    #[test]
    fn notice_failure_requests_shutdown_before_publish_and_preserves_source() {
        use std::io::Read;

        let current_status = current_status();
        let (mut transmit_message, _receive) = create_ring(1).unwrap();
        let (connection, mut peer) = UnixStream::pair().unwrap();
        peer.set_read_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        let bytes = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        let closures = std::cell::Cell::new(0);
        process_signal_with_notice(
            &MessageText::decode_message(&bytes).unwrap(),
            &current_status,
            &mut transmit_message,
            || {
                assert!(current_status.error.get().is_none());
                closures.set(closures.get() + 1);
                connection.shutdown(Shutdown::Both)
            },
            &mut || Err(std::io::Error::from_raw_os_error(5)),
        );
        assert_eq!(closures.get(), 1);
        assert_eq!(peer.read(&mut [0_u8; 1]).unwrap(), 0);
        let registration = current_status.error.get().unwrap();
        assert!(registration.close_out.is_none());
        let ErrorReceptionMonitor::Notice(detail) = registration.failure else {
            panic!("teclado.test_fallo_aviso_ausente");
        };
        assert_eq!(detail.errno, Some(5));
        assert_eq!(
            detail.class_kind,
            std::io::Error::from_raw_os_error(5).kind()
        );
        assert_eq!(
            std::error::Error::source(&registration.failure)
                .unwrap()
                .downcast_ref::<ErrorShutdownMonitor>(),
            Some(&detail)
        );
    }

    #[test]
    fn prior_failure_wins_over_notice_without_repeating_shutdown() {
        let current_status = current_status();
        let (mut transmit_message, receive) = create_ring(1).unwrap();
        drop(receive);
        let bytes = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        let closures = std::cell::Cell::new(0);
        let alerts = std::cell::Cell::new(0);
        process_signal_with_notice(
            &correspondence,
            &current_status,
            &mut transmit_message,
            || {
                closures.set(closures.get() + 1);
                Err(std::io::Error::from_raw_os_error(9))
            },
            &mut || {
                alerts.set(alerts.get() + 1);
                assert!(current_status.error.get().is_some());
                Err(std::io::Error::from_raw_os_error(5))
            },
        );
        process_signal_with_notice(
            &correspondence,
            &current_status,
            &mut transmit_message,
            || panic!("teclado.test_segundo_cierre"),
            &mut || {
                alerts.set(alerts.get() + 1);
                Err(std::io::Error::from(std::io::ErrorKind::WouldBlock))
            },
        );
        assert_eq!(closures.get(), 1);
        assert_eq!(alerts.get(), 2);
        let registration = current_status.error.get().unwrap();
        assert!(matches!(
            registration.failure,
            ErrorReceptionMonitor::ReceiverClosed
        ));
        assert_eq!(registration.close_out.unwrap().errno, Some(9));
    }

    #[test]
    fn notice_without_errno_preserves_error_class_and_close_failure() {
        let current_status = current_status();
        let (mut transmit_message, _receive) = create_ring(1).unwrap();
        let bytes = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        process_signal_with_notice(
            &MessageText::decode_message(&bytes).unwrap(),
            &current_status,
            &mut transmit_message,
            || Err(std::io::Error::from_raw_os_error(9)),
            &mut || Err(std::io::Error::from(std::io::ErrorKind::WouldBlock)),
        );
        let registration = current_status.error.get().unwrap();
        let ErrorReceptionMonitor::Notice(detail) = registration.failure else {
            panic!("teclado.test_fallo_aviso_ausente");
        };
        assert_eq!(detail.class_kind, std::io::ErrorKind::WouldBlock);
        assert_eq!(detail.errno, None);
        assert_eq!(registration.close_out.unwrap().errno, Some(9));
        assert!(matches!(
            registration.error(),
            ErrorMonitorKeyboard::ReceptionANDShutdown { .. }
        ));
    }

    fn response_of_source(value_type: TypeMessage, sender: Option<&str>) -> Vec<u8> {
        let mut buffer_data = [0_u8; 512];
        let data_fields = DataFields {
            serial_response: Some(17),
            sender: sender.map(StringValue::of_text),
            name_error: (value_type == TypeMessage::Error)
                .then_some(StringValue::of_text("org.blindtext.TestError")),
            signature: Some(MethodSignature::EMPTIES),
            ..DataFields::default()
        };
        WriterMessage::new(
            &mut buffer_data,
            OrderBytes::Small,
            (value_type, Flags::default()),
            18,
            &data_fields,
        )
        .unwrap()
        .complete()
        .unwrap()
        .to_vec()
    }

    #[test]
    fn replies_require_destination_and_only_bus_rejects_other_destinations() {
        for (value_type, sender, accepted_item) in [
            (TypeMessage::ReturnMethod, Some(":1.42"), true),
            (TypeMessage::ReturnMethod, Some(":1.43"), false),
            (TypeMessage::ReturnMethod, None, false),
            (
                TypeMessage::ReturnMethod,
                Some("org.freedesktop.DBus"),
                false,
            ),
            (TypeMessage::Error, Some(":1.42"), true),
            (TypeMessage::Error, Some(":1.43"), false),
            (TypeMessage::Error, None, false),
            (TypeMessage::Error, Some("org.freedesktop.DBus"), true),
        ] {
            let bytes = response_of_source(value_type, sender);
            let correspondence = MessageText::decode_message(&bytes).unwrap();
            assert_eq!(
                response_of_destination(&correspondence, Some(b":1.42")),
                accepted_item
            );
            assert!(!response_of_destination(&correspondence, None));
        }
        let bytes = response_of_source(TypeMessage::ReturnMethod, Some("org.freedesktop.DBus"));
        assert!(response_of_destination(
            &MessageText::decode_message(&bytes).unwrap(),
            Some(b"org.freedesktop.DBus"),
        ));
        let bytes = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        assert!(!response_of_destination(
            &MessageText::decode_message(&bytes).unwrap(),
            Some(b":1.42"),
        ));
    }

    #[test]
    fn watch_reclassifies_name_and_text_without_losing_cause() {
        for object_name in [
            "org.freedesktop.DBus.Error.UnknownMethod",
            "org.freedesktop.DBus.Error.UnknownInterface",
            "org.freedesktop.DBus.Error.UnknownObject",
        ] {
            let remote = ErrorRemoteMonitor {
                object_name: object_name.to_owned(),
                spoken_text: Some("detalle de esta apertura".to_owned()),
            };
            let pointer_name = remote.object_name.as_ptr();
            let pointer_text = remote.spoken_text.as_ref().unwrap().as_ptr();
            let error = classify_error_watch(ErrorMonitorKeyboard::Remote(remote));
            let ErrorMonitorKeyboard::MonitorNoAvailable(remote) = &error else {
                panic!("se esperaba monitor no disponible en esta apertura");
            };
            assert_eq!(remote.object_name, object_name);
            assert_eq!(
                remote.spoken_text.as_deref(),
                Some("detalle de esta apertura")
            );
            assert_eq!(remote.object_name.as_ptr(), pointer_name);
            assert_eq!(remote.spoken_text.as_ref().unwrap().as_ptr(), pointer_text);
            assert!(
                std::error::Error::source(&error)
                    .unwrap()
                    .is::<ErrorRemoteMonitor>()
            );
        }
    }

    #[test]
    fn watch_distinguishes_permission_timeout_and_missing_manager() {
        for object_name in [
            "org.freedesktop.DBus.Error.AccessDenied",
            "org.freedesktop.DBus.Error.NoReply",
            "org.freedesktop.DBus.Error.Timeout",
            "org.freedesktop.DBus.Error.NameHasNoOwner",
        ] {
            let error = classify_error_watch(ErrorMonitorKeyboard::Remote(ErrorRemoteMonitor {
                object_name: object_name.to_owned(),
                spoken_text: Some("conservar el detalle".to_owned()),
            }));
            let ErrorMonitorKeyboard::Remote(remote) = error else {
                panic!("el error remoto no indica ausencia de WatchKeyboard");
            };
            assert_eq!(remote.object_name, object_name);
            assert_eq!(remote.spoken_text.as_deref(), Some("conservar el detalle"));
        }
        let error = classify_error_watch(ErrorMonitorKeyboard::ManagerAbsent(ErrorRemoteMonitor {
            object_name: "org.freedesktop.DBus.Error.NameHasNoOwner".to_owned(),
            spoken_text: None,
        }));
        assert!(matches!(error, ErrorMonitorKeyboard::ManagerAbsent(_)));
        assert!(matches!(
            classify_error_watch(ErrorMonitorKeyboard::Deadline),
            ErrorMonitorKeyboard::Deadline,
        ));
        assert!(matches!(
            classify_error_watch(ErrorMonitorKeyboard::SenderResponseUnexpected),
            ErrorMonitorKeyboard::SenderResponseUnexpected,
        ));
    }
}

#[cfg(test)]
#[path = "shortcut_update_tests.rs"]
mod shortcut_update_tests;
