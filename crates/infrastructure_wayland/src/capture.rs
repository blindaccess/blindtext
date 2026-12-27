//! State and serialization of the full keyboard capture.

use crate::keyboard::{INTERFACE_MONITOR_KEYBOARD, PATH_MONITOR_KEYBOARD};
use infrastructure_dbus::{
    DataFields, DirectoryPath, ErrorCable, MethodSignature, OrderBytes, WriterMessage,
    validate_name_bus,
};

const METHOD_CAPTURE: &str = "GrabKeyboard";
const METHOD_RELEASE: &str = "UngrabKeyboard";

/// Visible result of the capture state, even while a call is in flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateCaptureKeyboard {
    pub confirmed_item: bool,
    pub goal: bool,
    pub in_flight: bool,
}

/// Coordinates the confirmed capture, one active call and the last pending target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CaptureTotal {
    confirmed_item: bool,
    pending: Option<bool>,
}

impl CaptureTotal {
    /// Updates the target, keeping only the most recent change.
    pub(crate) fn schedule(&mut self, activate: bool, in_flight: Option<bool>) {
        let goal_in_path = in_flight.unwrap_or(self.confirmed_item);
        self.pending = (goal_in_path != activate).then_some(activate);
    }

    /// Returns the last target not yet sent.
    #[must_use]
    pub(crate) const fn pending(self) -> Option<bool> {
        self.pending
    }

    /// Records the successful send and removes the target that just went out.
    pub(crate) fn sent_item(&mut self) {
        self.pending = None;
    }

    /// Applies a confirmation and removes only a target that is already satisfied.
    pub(crate) fn confirm(&mut self, activate: bool) {
        self.confirmed_item = activate;
        if self.pending == Some(activate) {
            self.pending = None;
        }
    }

    /// Combines the confirmed state with the target in flight and the pending change.
    #[must_use]
    pub(crate) const fn current_status(self, in_flight: Option<bool>) -> StateCaptureKeyboard {
        StateCaptureKeyboard {
            confirmed_item: self.confirmed_item,
            goal: match self.pending {
                Some(goal) => goal,
                None => match in_flight {
                    Some(goal) => goal,
                    None => self.confirmed_item,
                },
            },
            in_flight: in_flight.is_some(),
        }
    }
}

/// Writes an empty call to activate or release the keyboard capture.
///
/// The destination must be the unique name of the monitor's owner.
///
/// # Errors
/// Returns an error if the destination is not a valid unique name or the buffer is not big enough.
pub(crate) fn write_capture_total(
    buffer_data: &mut [u8],
    serial: u32,
    destination: &str,
    activate: bool,
) -> Result<usize, ErrorCable> {
    if !destination.starts_with(':') || validate_name_bus(destination.as_bytes()).is_err() {
        return Err(ErrorCable::NameBusInvalid);
    }
    let file_path = DirectoryPath::new_instance(PATH_MONITOR_KEYBOARD.as_bytes())?;
    let method = if activate {
        METHOD_CAPTURE
    } else {
        METHOD_RELEASE
    };
    let data_fields = DataFields::call_method(
        Some(destination),
        file_path,
        INTERFACE_MONITOR_KEYBOARD,
        method,
        MethodSignature::EMPTIES,
    );
    Ok(
        WriterMessage::call_method(buffer_data, OrderBytes::Small, serial, &data_fields)?
            .complete()?
            .len(),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;
    use infrastructure_dbus::{MessageText, TypeMessage};

    #[test]
    fn coalesces_in_flight_changes_to_last_target_and_preserves_opposite() {
        let mut capture = CaptureTotal::default();
        capture.schedule(true, None);
        assert_eq!(capture.pending(), Some(true));
        assert_eq!(
            capture.current_status(None),
            StateCaptureKeyboard {
                confirmed_item: false,
                goal: true,
                in_flight: false,
            }
        );

        capture.sent_item();
        capture.schedule(false, Some(true));
        assert_eq!(capture.pending(), Some(false));
        assert!(!capture.current_status(Some(true)).goal);
        capture.confirm(true);
        assert_eq!(capture.pending(), Some(false));
        assert!(capture.current_status(Some(true)).confirmed_item);

        capture.sent_item();
        assert_eq!(capture.pending(), None);
        assert!(!capture.current_status(Some(false)).goal);
        capture.confirm(false);
        assert_eq!(
            capture.current_status(None),
            StateCaptureKeyboard {
                confirmed_item: false,
                goal: false,
                in_flight: false,
            }
        );
    }

    #[test]
    fn consecutive_targets_clear_without_call_when_confirmation_is_satisfied() {
        let mut capture = CaptureTotal::default();
        capture.schedule(true, None);
        capture.schedule(false, None);
        assert_eq!(capture.pending(), None);
        capture.schedule(true, None);
        capture.confirm(true);
        assert_eq!(capture.pending(), None);
        assert!(capture.current_status(None).confirmed_item);
    }

    fn verify_message(activate: bool, method: &str) {
        let mut bytes = [0_u8; 512];
        let length = write_capture_total(&mut bytes, 17, ":1.42", activate).unwrap();
        let correspondence = MessageText::decode_message(&bytes[..length]).unwrap();
        let masthead = correspondence.masthead();
        assert_eq!(masthead.fixed.order, OrderBytes::Small);
        assert_eq!(masthead.fixed.value_type, TypeMessage::CallMethod);
        assert_eq!(masthead.fixed.serial, 17);
        assert_eq!(
            masthead
                .data_fields
                .file_path
                .map(DirectoryPath::spoken_text),
            Some(PATH_MONITOR_KEYBOARD)
        );
        assert_eq!(
            masthead
                .data_fields
                .interface
                .map(infrastructure_dbus::StringValue::bytes),
            Some(INTERFACE_MONITOR_KEYBOARD.as_bytes())
        );
        assert_eq!(
            masthead
                .data_fields
                .member
                .map(infrastructure_dbus::StringValue::bytes),
            Some(method.as_bytes())
        );
        assert_eq!(
            masthead
                .data_fields
                .destination
                .map(infrastructure_dbus::StringValue::bytes),
            Some(b":1.42".as_slice())
        );
        assert_eq!(masthead.data_fields.signature_body().bytes(), b"");
        assert_eq!(correspondence.message_body().remaining(), 0);
    }

    #[test]
    fn writes_capture_and_release_methods_without_body() {
        verify_message(true, METHOD_CAPTURE);
        verify_message(false, METHOD_RELEASE);
    }

    #[test]
    fn rejects_insufficient_capacity_before_writing_to_buffer() {
        let mut bytes = [0xA5_u8; 128];
        assert_eq!(
            write_capture_total(&mut bytes, 17, "org.ejemplo.Servicio", true),
            Err(ErrorCable::NameBusInvalid)
        );
        assert!(bytes.iter().all(|byte| *byte == 0xA5));

        assert!(matches!(
            write_capture_total(&mut bytes[..4], 17, ":1.42", false),
            Err(ErrorCable::BufferInsufficient { .. })
        ));
    }
}
