//! `Registry.RegisterEvent` request with its property list.
//!
//! `RegisterEvent(s event, as properties, s app_bus_name)`. `event` has the form
//! `class:major_type:minor_type:detail`, with everything except the optional class. `properties` is
//! the list of properties the reader wants to receive with the event. `app_bus_name` limits the
//! request to one application; empty means all.

#[cfg(target_os = "linux")]
use crate::applications::sender_of;
#[cfg(target_os = "linux")]
use crate::batch::ArgumentsBatch;
#[cfg(target_os = "linux")]
use crate::event_list::{RECORD_DESTINATION, RECORD_PATH};
#[cfg(target_os = "linux")]
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_REGISTRY, METHOD_ORG_A11Y_ATSPI_REGISTRY_REGISTER_EVENT,
};
use crate::generated::requests::{
    write_request_org_a11y_atspi_registry_deregister_event,
    write_request_org_a11y_atspi_registry_register_event,
};
#[cfg(target_os = "linux")]
use crate::session::{Call, ErrorSession, RequestBatch, SessionBus};
#[cfg(target_os = "linux")]
use infrastructure_dbus::decode_response_empties;
use infrastructure_dbus::{ErrorCable, TypeUnique, Writer};

/// Signature of the `RegisterEvent` body.
pub const SIGNATURE_REGISTER_EVENT: &str = "sass";

/// Signature of the `DeregisterEvent` body.
pub const SIGNATURE_UNREGISTER_EVENT: &str = "ss";

#[cfg(target_os = "linux")]
pub(crate) const fn request_register_event(input_event: &str) -> RequestBatch<'_> {
    RequestBatch {
        destination: Some(RECORD_DESTINATION),
        file_path: RECORD_PATH,
        interface: INTERFACE_ORG_A11Y_ATSPI_REGISTRY,
        member: METHOD_ORG_A11Y_ATSPI_REGISTRY_REGISTER_EVENT,
        call_arguments: ArgumentsBatch::RegisterEvent(input_event),
    }
}

// Subscribe one event with the shared property list, and give the name of the registry.
#[cfg(target_os = "linux")]
pub(crate) fn register_event(bus: &mut SessionBus, event: &str) -> Result<String, ErrorSession> {
    let request = request_register_event(event);
    bus.invoke(
        Call {
            destination: Some(RECORD_DESTINATION),
            file_path: request.file_path,
            interface: request.interface,
            member: request.member,
            signature: request.call_arguments.signature(),
        },
        |output_writer| request.call_arguments.author(output_writer),
        |correspondence| {
            decode_response_empties(correspondence)?;
            Ok(sender_of(correspondence).unwrap_or_default().to_owned())
        },
    )
}

/// Writes the `RegisterEvent` body. Does not reserve memory.
///
/// # Errors
/// [`ErrorCable::NulInString`] if any text contains a nul, or [`ErrorCable::BufferInsufficient`].
pub fn write_register_event(
    output_writer: &mut Writer<'_>,
    input_event: &str,
    properties: &[&str],
    name_bus_application: &str,
) -> Result<(), ErrorCable> {
    write_request_org_a11y_atspi_registry_register_event(
        output_writer,
        input_event,
        |output_writer| {
            let mark = output_writer.open_list(TypeUnique::new(b"s")?)?;
            for property in properties {
                output_writer.write_string(property)?;
            }
            output_writer.close_list(mark)
        },
        name_bus_application,
    )
}

/// Writes the `DeregisterEvent` body for all applications. Does not reserve memory.
///
/// # Errors
/// [`ErrorCable::NulInString`] if the text contains a nul, or [`ErrorCable::BufferInsufficient`].
pub fn write_unregister_event(
    output_writer: &mut Writer<'_>,
    input_event: &str,
) -> Result<(), ErrorCable> {
    write_request_org_a11y_atspi_registry_deregister_event(output_writer, input_event, "")
}
