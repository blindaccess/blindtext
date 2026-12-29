//! Address of the accessibility bus: environment variable or `org.a11y.Bus.GetAddress`.
//!
//! Search order, same as libatspi: first `AT_SPI_BUS_ADDRESS`; if it does not exist, the session
//! bus is asked. Here there is only pure logic; the connection lives in `session`.

use infrastructure_dbus::{ErrorResponse, MessageText, TypeMessage};

/// Name of the variable that forces the address.
pub const VARIABLE_DIRECTION_ACCESSIBILITY: &str = "AT_SPI_BUS_ADDRESS";
/// Name of the variable with the session bus address.
pub const VARIABLE_DIRECTION_SESSION: &str = "DBUS_SESSION_BUS_ADDRESS";

/// Service that provides the address on the session bus.
pub const DESTINATION_BUS_ACCESSIBILITY: &str = "org.a11y.Bus";
/// Path of the object that provides the address.
pub const PATH_BUS_ACCESSIBILITY: &[u8] = b"/org/a11y/bus";
/// Interface of the `GetAddress` method.
pub const INTERFACE_BUS_ACCESSIBILITY: &str = "org.a11y.Bus";
/// Member that returns the address.
pub const MEMBER_GET_DIRECTION: &str = "GetAddress";
/// Signature of the `GetAddress` reply.
pub const SIGNATURE_RESPONSE_DIRECTION: &str = "s";

/// Where the accessibility bus address came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceDirection {
    /// The `AT_SPI_BUS_ADDRESS` variable.
    Environment,
    /// The reply of `org.a11y.Bus.GetAddress` on the session bus.
    BusSession,
}

/// The address from the environment variable, if it has anything. An empty variable counts as
/// absent.
#[must_use]
pub fn direction_from_environment(input_value: Option<&str>) -> Option<&str> {
    input_value.filter(|direction_value| !direction_value.trim().is_empty())
}

/// Decodes the `GetAddress` reply: a single text with the address.
///
/// # Errors
/// The message is not a reply with signature `s`, or there are extra bytes.
pub fn decode_response_direction<'a>(
    correspondence: &MessageText<'a>,
) -> Result<&'a str, ErrorResponse> {
    let masthead = correspondence.masthead();
    match masthead.fixed.value_type {
        TypeMessage::ReturnMethod => {}
        TypeMessage::Error => return Err(ErrorResponse::ErrorRemote),
        _ => return Err(ErrorResponse::NoIsResponse),
    }
    if masthead.data_fields.signature_body().bytes() != SIGNATURE_RESPONSE_DIRECTION.as_bytes() {
        return Err(ErrorResponse::SignatureUnexpected {
            expected_item: SIGNATURE_RESPONSE_DIRECTION,
        });
    }
    let mut message_body = correspondence.message_body();
    let direction_value = message_body.read_string()?.spoken_text()?;
    if message_body.remaining() != 0 {
        return Err(ErrorResponse::DataLeftovers {
            remaining_excess: message_body.remaining(),
        });
    }
    Ok(direction_value)
}
