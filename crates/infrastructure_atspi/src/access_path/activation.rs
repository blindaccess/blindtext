//! Turns the accessibility on through the session bus.

use infrastructure_dbus::{Amount, TypeUnique, decode_response_empties, decode_response_get};

use super::{DESTINATION_BUS_ACCESSIBILITY, INTERFACE_PROPERTIES, PATH_BUS_ACCESSIBILITY};
use crate::session::{Call, ErrorSession, SessionBus};

const INTERFACE_STATE: &str = "org.a11y.Status";
const PROPERTY_ENABLED: &str = "IsEnabled";

/// What happened with `IsEnabled`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResultActivation {
    /// Value it had before it was touched.
    pub was_enabled: bool,
    /// True was written because it was off.
    pub was_written: bool,
}

/// Reads `org.a11y.Status.IsEnabled` on the session bus.
///
/// # Errors
/// The call fails, or the property is not a boolean.
pub fn read_enabled(session: &mut SessionBus) -> Result<bool, ErrorSession> {
    session.invoke(
        Call {
            destination: Some(DESTINATION_BUS_ACCESSIBILITY),
            file_path: PATH_BUS_ACCESSIBILITY,
            interface: INTERFACE_PROPERTIES,
            member: "Get",
            signature: b"ss",
        },
        |output_writer| {
            output_writer.write_string(INTERFACE_STATE)?;
            output_writer.write_string(PROPERTY_ENABLED)
        },
        |correspondence| match decode_response_get(correspondence)?.input_value()? {
            Amount::Boolean(on) => Ok(on),
            _ => Err(ErrorSession::TypeUnexpected(PROPERTY_ENABLED)),
        },
    )
}

/// Writes `org.a11y.Status.IsEnabled` on the session bus.
///
/// # Errors
/// The call fails or the service rejects the write.
pub fn write_enabled(session: &mut SessionBus, on: bool) -> Result<(), ErrorSession> {
    session.invoke(
        Call {
            destination: Some(DESTINATION_BUS_ACCESSIBILITY),
            file_path: PATH_BUS_ACCESSIBILITY,
            interface: INTERFACE_PROPERTIES,
            member: "Set",
            signature: b"ssv",
        },
        |output_writer| {
            output_writer.write_string(INTERFACE_STATE)?;
            output_writer.write_string(PROPERTY_ENABLED)?;
            output_writer.open_variant(TypeUnique::new(b"b")?)?;
            output_writer.write_boolean(on)?;
            output_writer.close_variant();
            Ok(())
        },
        |correspondence| Ok(decode_response_empties(correspondence)?),
    )
}

/// Reads `IsEnabled` and, if false, writes true.
///
/// # Errors
/// The read or the write fails.
pub fn activate_if_does_missing(
    session: &mut SessionBus,
) -> Result<ResultActivation, ErrorSession> {
    let was_enabled = read_enabled(session)?;
    if !was_enabled {
        write_enabled(session, true)?;
    }
    Ok(ResultActivation {
        was_enabled,
        was_written: !was_enabled,
    })
}
