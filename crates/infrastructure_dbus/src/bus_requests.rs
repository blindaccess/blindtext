//! Pure construction of calls to the D-Bus bus administration service.
//!
//! Produces messages over a borrowed buffer; it does not send requests or wait for replies.

use crate::faults::ErrorCable;
use crate::masthead::DataFields;
use crate::order::OrderBytes;
use crate::outgoing_message::WriterMessage;
use crate::signature::MethodSignature;
use crate::string::DirectoryPath;

const DESTINATION_BUS: &str = "org.freedesktop.DBus";
const INTERFACE_BUS: &str = "org.freedesktop.DBus";
const PATH_BUS: &[u8] = b"/org/freedesktop/DBus";

/// Bus administration call that can be written as a D-Bus message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestBus<'a> {
    Hello,
    AddMatch(&'a str),
    RemoveMatch(&'a str),
    RequestName(&'a str, u32),
    ReleaseName(&'a str),
    GetNameOwner(&'a str),
    GetConnectionUnixProcessID(&'a str),
    GetConnectionUnixUser(&'a str),
    NameHasOwner(&'a str),
}

impl RequestBus<'_> {
    /// Writes a method call into the borrowed buffer and returns the bytes of the message.
    ///
    /// # Errors
    /// Returns errors for signature, field validation, serial or buffer capacity.
    pub fn author<'a>(
        &self,
        buffer_data: &'a mut [u8],
        order: OrderBytes,
        serial: u32,
    ) -> Result<&'a [u8], ErrorCable> {
        let (member, signature_bytes, string, option_flags) = self.call_arguments();
        let file_path = DirectoryPath::new_instance(PATH_BUS)?;
        let signature = MethodSignature::new_instance(signature_bytes)?;
        let data_fields = DataFields::call_method(
            Some(DESTINATION_BUS),
            file_path,
            INTERFACE_BUS,
            member,
            signature,
        );
        let mut correspondence =
            WriterMessage::call_method(buffer_data, order, serial, &data_fields)?;
        if let Some(input_value) = string {
            correspondence.message_body().write_string(input_value)?;
        }
        if let Some(input_value) = option_flags {
            correspondence.message_body().write_u32(input_value)?;
        }
        correspondence.complete()
    }

    fn call_arguments(&self) -> (&'static str, &'static [u8], Option<&str>, Option<u32>) {
        match self {
            Self::Hello => ("Hello", b"", None, None),
            Self::AddMatch(rule_set) => ("AddMatch", b"s", Some(rule_set), None),
            Self::RemoveMatch(rule_set) => ("RemoveMatch", b"s", Some(rule_set), None),
            Self::RequestName(object_name, option_flags) => {
                ("RequestName", b"su", Some(object_name), Some(*option_flags))
            }
            Self::ReleaseName(object_name) => ("ReleaseName", b"s", Some(object_name), None),
            Self::GetNameOwner(object_name) => ("GetNameOwner", b"s", Some(object_name), None),
            Self::GetConnectionUnixProcessID(object_name) => {
                ("GetConnectionUnixProcessID", b"s", Some(object_name), None)
            }
            Self::GetConnectionUnixUser(object_name) => {
                ("GetConnectionUnixUser", b"s", Some(object_name), None)
            }
            Self::NameHasOwner(object_name) => ("NameHasOwner", b"s", Some(object_name), None),
        }
    }
}

#[cfg(test)]
mod test_suite {
    use crate::faults::ErrorCable;
    use crate::masthead::{MessageText, TypeMessage};
    use crate::order::OrderBytes;

    use super::RequestBus;

    fn verify_call(
        submission: RequestBus<'_>,
        member: &str,
        signature: &[u8],
        argument: Option<&str>,
        option_flags: Option<u32>,
    ) {
        for order in [OrderBytes::Small, OrderBytes::Large] {
            let mut buffer_data = [0_u8; 512];
            let bytes = submission.author(&mut buffer_data, order, 17).unwrap();
            let correspondence = MessageText::decode_message(bytes).unwrap();
            let masthead = correspondence.masthead();
            assert_eq!(masthead.fixed.order, order);
            assert_eq!(masthead.fixed.value_type, TypeMessage::CallMethod);
            assert_eq!(masthead.fixed.serial, 17);
            assert_eq!(
                masthead.data_fields.file_path.unwrap().bytes(),
                b"/org/freedesktop/DBus"
            );
            assert_eq!(
                masthead.data_fields.interface.unwrap().bytes(),
                b"org.freedesktop.DBus"
            );
            assert_eq!(
                masthead.data_fields.member.unwrap().bytes(),
                member.as_bytes()
            );
            assert_eq!(
                masthead.data_fields.destination.unwrap().bytes(),
                b"org.freedesktop.DBus"
            );
            assert_eq!(masthead.data_fields.signature_body().bytes(), signature);

            let mut message_body = correspondence.message_body();
            if let Some(argument_expected) = argument {
                assert_eq!(
                    message_body.read_string().unwrap().spoken_text().unwrap(),
                    argument_expected
                );
            }
            if let Some(flags_expected) = option_flags {
                assert_eq!(message_body.read_u32().unwrap(), flags_expected);
            }
            assert_eq!(message_body.remaining(), 0);
        }
    }

    #[test]
    fn writes_hello_without_arguments() {
        verify_call(RequestBus::Hello, "Hello", b"", None, None);
    }

    #[test]
    fn queries_credentials_for_specified_unique_name() {
        verify_call(
            RequestBus::GetConnectionUnixProcessID(":1.42"),
            "GetConnectionUnixProcessID",
            b"s",
            Some(":1.42"),
            None,
        );
        verify_call(
            RequestBus::GetConnectionUnixUser(":1.42"),
            "GetConnectionUnixUser",
            b"s",
            Some(":1.42"),
            None,
        );
    }

    #[test]
    fn writes_add_match_with_string_rule() {
        verify_call(
            RequestBus::AddMatch("type='signal',interface='org.example.Evento'"),
            "AddMatch",
            b"s",
            Some("type='signal',interface='org.example.Evento'"),
            None,
        );
    }

    #[test]
    fn writes_remove_match_with_string_rule() {
        verify_call(
            RequestBus::RemoveMatch("type='signal',member='NameOwnerChanged'"),
            "RemoveMatch",
            b"s",
            Some("type='signal',member='NameOwnerChanged'"),
            None,
        );
    }

    #[test]
    fn writes_request_name_with_name_and_flags() {
        verify_call(
            RequestBus::RequestName("org.example.Servicio", 5),
            "RequestName",
            b"su",
            Some("org.example.Servicio"),
            Some(5),
        );
    }

    #[test]
    fn writes_release_name_with_name() {
        verify_call(
            RequestBus::ReleaseName("org.example.Servicio"),
            "ReleaseName",
            b"s",
            Some("org.example.Servicio"),
            None,
        );
    }

    #[test]
    fn writes_get_name_owner_with_name() {
        verify_call(
            RequestBus::GetNameOwner("org.example.Servicio"),
            "GetNameOwner",
            b"s",
            Some("org.example.Servicio"),
            None,
        );
    }

    #[test]
    fn writes_name_has_owner_with_name() {
        verify_call(
            RequestBus::NameHasOwner("org.example.Servicio"),
            "NameHasOwner",
            b"s",
            Some("org.example.Servicio"),
            None,
        );
    }

    #[test]
    fn propagates_insufficient_buffer_and_rejects_zero_serial() {
        let mut compact_object = [0_u8; 8];
        assert!(matches!(
            RequestBus::Hello.author(&mut compact_object, OrderBytes::Small, 1),
            Err(ErrorCable::BufferInsufficient { .. })
        ));

        let mut sufficient = [0_u8; 256];
        assert_eq!(
            RequestBus::Hello.author(&mut sufficient, OrderBytes::Small, 0),
            Err(ErrorCable::SerialZero)
        );
    }
}
