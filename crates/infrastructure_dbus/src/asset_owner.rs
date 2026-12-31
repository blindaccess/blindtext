//! Decodes `NameOwnerChanged` signals with views borrowed from the input buffer.

use thiserror::Error;

use crate::faults::ErrorCable;
use crate::masthead::{Header, MessageText, TypeMessage};
use crate::string::{DirectoryPath, StringValue};

const INTERFACE_BUS: &[u8] = b"org.freedesktop.DBus";
const MEMBER_CHANGE_OWNER: &[u8] = b"NameOwnerChanged";
const SIGNATURE_CHANGE_OWNER: &[u8] = b"sss";
const PATH_BUS: &[u8] = b"/org/freedesktop/DBus";
const SENDER_BUS: &[u8] = b"org.freedesktop.DBus";

/// Bus names before and after an owner change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeOwner<'a> {
    pub object_name: &'a str,
    pub owner_previous: &'a str,
    pub owner_new: &'a str,
}

/// Error when interpreting the body of a `NameOwnerChanged` signal.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum ErrorOwner {
    #[error(transparent)]
    Cable(#[from] ErrorCable),
    #[error("la señal NameOwnerChanged debe tener firma sss")]
    SignatureInvalidates,
    #[error("sobran {remaining_excess} bytes después de los tres nombres")]
    DataLeftovers { remaining_excess: usize },
}

/// Whether the bus itself sent this message as an owner change.
fn is_change_owner(masthead: &Header<'_>) -> bool {
    let data_fields = &masthead.data_fields;
    masthead.fixed.value_type == TypeMessage::Signal
        && data_fields.file_path.map(DirectoryPath::bytes) == Some(PATH_BUS)
        && data_fields.interface.map(StringValue::bytes) == Some(INTERFACE_BUS)
        && data_fields.member.map(StringValue::bytes) == Some(MEMBER_CHANGE_OWNER)
        && data_fields.sender.map(StringValue::bytes) == Some(SENDER_BUS)
}

/// Returns the three borrowed names if the message is `NameOwnerChanged`.
///
/// Signals of another type, interface or member are considered foreign and return `Ok(None)`. Only
/// the UTF-8 of the matching body is validated; its strings are not copied.
///
/// # Errors
/// Returns an error if the signature is not `sss`, if the body is malformed, or if any byte is left
/// over.
pub fn decode_change_owner<'a>(
    correspondence: &MessageText<'a>,
) -> Result<Option<ChangeOwner<'a>>, ErrorOwner> {
    let masthead = correspondence.masthead();
    if !is_change_owner(masthead) {
        return Ok(None);
    }
    if masthead.data_fields.signature_body().bytes() != SIGNATURE_CHANGE_OWNER {
        return Err(ErrorOwner::SignatureInvalidates);
    }

    let mut message_body = correspondence.message_body();
    let object_name = message_body.read_string()?.spoken_text()?;
    let owner_previous = message_body.read_string()?.spoken_text()?;
    let owner_new = message_body.read_string()?.spoken_text()?;
    let remaining_excess = message_body.remaining();
    if remaining_excess > 0 {
        return Err(ErrorOwner::DataLeftovers { remaining_excess });
    }

    Ok(Some(ChangeOwner {
        object_name,
        owner_previous,
        owner_new,
    }))
}

#[cfg(test)]
mod test_suite {
    use super::{ChangeOwner, ErrorOwner, PATH_BUS, decode_change_owner};
    use crate::faults::ErrorCable;
    use crate::masthead::{DataFields, MessageText};
    use crate::order::OrderBytes;
    use crate::outgoing_message::WriterMessage;
    use crate::signature::MethodSignature;
    use crate::string::{DirectoryPath, StringValue};

    fn event_signal(signature: &[u8], strings: &[&str]) -> Vec<u8> {
        signal_with_identity(PATH_BUS, "org.freedesktop.DBus", signature, strings)
    }

    fn signal_with_identity(
        path_bytes: &[u8],
        sender: &str,
        signature: &[u8],
        strings: &[&str],
    ) -> Vec<u8> {
        let mut buffer_data = [0_u8; 256];
        let mut data_fields = DataFields::event_signal(
            DirectoryPath::new(path_bytes).unwrap(),
            "org.freedesktop.DBus",
            "NameOwnerChanged",
            MethodSignature::new(signature).unwrap(),
        );
        data_fields.sender = Some(StringValue::of_text(sender));
        let mut correspondence =
            WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 1, &data_fields)
                .unwrap();
        for string in strings {
            correspondence.message_body().write_string(string).unwrap();
        }
        correspondence.complete().unwrap().to_vec()
    }

    fn signal_foreign() -> Vec<u8> {
        let mut buffer_data = [0_u8; 128];
        let data_fields = DataFields::event_signal(
            DirectoryPath::new(b"/org/example/Bus").unwrap(),
            "org.example.Bus",
            "NameOwnerChanged",
            MethodSignature::EMPTIES,
        );
        WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 1, &data_fields)
            .unwrap()
            .complete()
            .unwrap()
            .to_vec()
    }

    fn call_with_name_of_signal() -> Vec<u8> {
        let mut buffer_data = [0_u8; 256];
        let data_fields = DataFields::call_method(
            Some("org.freedesktop.DBus"),
            DirectoryPath::new(b"/org/freedesktop/DBus").unwrap(),
            "org.freedesktop.DBus",
            "NameOwnerChanged",
            MethodSignature::new(b"sss").unwrap(),
        );
        let mut correspondence =
            WriterMessage::call_method(&mut buffer_data, OrderBytes::Small, 1, &data_fields)
                .unwrap();
        for string in ["org.example.Servicio", ":1.2", ":1.3"] {
            correspondence.message_body().write_string(string).unwrap();
        }
        correspondence.complete().unwrap().to_vec()
    }

    #[test]
    fn decodes_event_and_returns_borrowed_views() {
        let bytes = event_signal(b"sss", &["org.example.Servicio", ":1.2", ""]);
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert_eq!(
            decode_change_owner(&correspondence),
            Ok(Some(ChangeOwner {
                object_name: "org.example.Servicio",
                owner_previous: ":1.2",
                owner_new: "",
            }))
        );
    }

    #[test]
    fn returns_none_for_foreign_signal() {
        let bytes = signal_foreign();
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert_eq!(decode_change_owner(&correspondence), Ok(None));

        let bytes = call_with_name_of_signal();
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert_eq!(decode_change_owner(&correspondence), Ok(None));
    }

    #[test]
    fn discards_signals_forged_by_sender_or_path() {
        for bytes in [
            signal_with_identity(PATH_BUS, ":1.72", b"sss", &["a", "b", "c"]),
            signal_with_identity(
                b"/org/example/DBus",
                "org.freedesktop.DBus",
                b"sss",
                &["a", "b", "c"],
            ),
        ] {
            let correspondence = MessageText::decode_message(&bytes).unwrap();
            assert_eq!(decode_change_owner(&correspondence), Ok(None));
        }
    }

    #[test]
    fn rejects_non_sss_signature() {
        let bytes = event_signal(b"ss", &["org.example.Servicio", ":1.2"]);
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert_eq!(
            decode_change_owner(&correspondence),
            Err(ErrorOwner::SignatureInvalidates)
        );
    }

    #[test]
    fn rejects_body_with_trailing_data() {
        let bytes = event_signal(b"sss", &["org.example.Servicio", ":1.2", ":1.3", "extra"]);
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert!(matches!(
            decode_change_owner(&correspondence),
            Err(ErrorOwner::DataLeftovers { remaining_excess }) if remaining_excess > 0
        ));
    }

    #[test]
    fn propagates_invalid_body_utf8() {
        let mut bytes = event_signal(b"sss", &["org.example.Servicio", ":1.2", ":1.3"]);
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        let startup_state = correspondence.masthead().fixed.start_body;
        let item_position = startup_state + 4;
        if let Some(byte) = bytes.get_mut(item_position) {
            *byte = 0xff;
        }
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert!(matches!(
            decode_change_owner(&correspondence),
            Err(ErrorOwner::Cable(ErrorCable::Utf8Invalid { .. }))
        ));
    }
}
