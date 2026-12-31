//! The answers of the bus to the requests made when connecting.

use infrastructure_dbus::{
    MessageText, ResponseRequestName, StringValue, TypeMessage, decode_response_get_name_owner,
    decode_response_request_name,
};

use super::super::ErrorOwnMonitor;

// The place of each request in the connection.
pub(super) const RULE_SERIAL: u32 = 2;
pub(super) const OWNER_SERIAL: u32 = 3;
const NAME_SERIAL: u32 = 4;
/// How the bus says that nobody has a name.
const WITHOUT_OWNER: &[u8] = b"org.freedesktop.DBus.Error.NameHasNoOwner";

/// Reads one answer, if it is to one of those requests.
pub(super) fn read_answer(
    message: &MessageText<'_>,
    reader: &mut Option<String>,
    named: &mut bool,
) -> Result<(), ErrorOwnMonitor> {
    let header = message.masthead();
    match header.data_fields.serial_response {
        // Without the rule nobody tells who the reader is, so no key would reach it.
        Some(RULE_SERIAL) if header.fixed.value_type == TypeMessage::Error => {
            return Err(ErrorOwnMonitor::RuleRefused);
        }
        Some(OWNER_SERIAL) => *reader = read_owner(message)?,
        Some(NAME_SERIAL) => {
            if decode_response_request_name(message)? != ResponseRequestName::OwnerPrimary {
                return Err(ErrorOwnMonitor::NameTaken);
            }
            *named = true;
        }
        _ => {}
    }
    Ok(())
}

/// Reads who the reader is. Without one the bus answers with an error of its own, and after any other
/// one nobody would tell who it is.
fn read_owner(message: &MessageText<'_>) -> Result<Option<String>, ErrorOwnMonitor> {
    let header = message.masthead();
    if header.fixed.value_type != TypeMessage::Error {
        return Ok(Some(decode_response_get_name_owner(message)?.to_owned()));
    }
    let error = header.data_fields.name_error.map(StringValue::bytes);
    if error == Some(WITHOUT_OWNER) {
        Ok(None)
    } else {
        Err(ErrorOwnMonitor::ReaderUnknown)
    }
}
