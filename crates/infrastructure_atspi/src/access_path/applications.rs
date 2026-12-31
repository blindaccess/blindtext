//! Queries to the desktop of the accessibility registry.

use infrastructure_dbus::{Amount, MessageText};

use crate::applications::PATH_DESKTOP;
use crate::batch::ArgumentsBatch;
use crate::event_list::RECORD_DESTINATION;
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_ACCESSIBLE, METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_CHILDREN,
};
use crate::session::{Call, ErrorSession, RequestBatch, SessionBus};

use super::AccessibleObject;

/// Lists the applications: the children of the registry root, which is the desktop.
///
/// # Errors
/// The `GetChildren` call fails or its reply is not `a(so)`.
pub fn list_applications(
    accessibility: &mut SessionBus,
) -> Result<Vec<AccessibleObject>, ErrorSession> {
    let request = request_applications();
    accessibility.invoke(
        Call {
            destination: Some(RECORD_DESTINATION),
            file_path: request.file_path,
            interface: request.interface,
            member: request.member,
            signature: request.call_arguments.signature(),
        },
        |output_writer| request.call_arguments.author(output_writer),
        read_children,
    )
}

pub(crate) const fn request_applications() -> RequestBatch<'static> {
    RequestBatch {
        destination: Some(RECORD_DESTINATION),
        file_path: PATH_DESKTOP.as_bytes(),
        interface: INTERFACE_ORG_A11Y_ATSPI_ACCESSIBLE,
        member: METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_CHILDREN,
        call_arguments: ArgumentsBatch::NothingSelected,
    }
}

pub(crate) fn read_children(
    correspondence: &MessageText<'_>,
) -> Result<Vec<AccessibleObject>, ErrorSession> {
    if correspondence
        .masthead()
        .data_fields
        .signature_body()
        .bytes()
        != b"a(so)"
    {
        return Err(ErrorSession::TypeUnexpected("GetChildren"));
    }
    let mut children = Vec::new();
    for input_value in correspondence.input_values() {
        let Amount::List(listing) = input_value? else {
            return Err(ErrorSession::TypeUnexpected("GetChildren"));
        };
        for element in listing {
            let Amount::Structure(mut data_fields) = element? else {
                return Err(ErrorSession::TypeUnexpected("GetChildren"));
            };
            let (Some(Ok(Amount::StringValue(sender))), Some(Ok(Amount::DirectoryPath(path)))) =
                (data_fields.next(), data_fields.next())
            else {
                return Err(ErrorSession::TypeUnexpected("GetChildren"));
            };
            children.push(AccessibleObject {
                sender: sender.spoken_text()?.to_owned(),
                file_path: path.spoken_text().to_owned(),
            });
        }
    }
    Ok(children)
}
