use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_COMPONENT, METHOD_ORG_A11Y_ATSPI_COMPONENT_GET_SIZE,
};
use crate::generated::responses::read_response_org_a11y_atspi_component_get_size;
use crate::session::{Call, ErrorSession, SessionBus};
use domain::ReferenceObject;

mod space;
pub use space::{ComponentLayer, PointWindow, read_center, read_layer, read_path_in_point};

/// Size of a component in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SizeComponent {
    pub width: u32,
    pub high: u32,
}

/// Reads the size published by `Component.GetSize`.
///
/// # Errors
/// The query failed, or the reply contained invalid dimensions.
pub fn read_size_component(
    session: &mut SessionBus,
    accessible_object: ReferenceObject<'_>,
) -> Result<SizeComponent, ErrorSession> {
    session.invoke(
        Call {
            destination: Some(accessible_object.sender),
            file_path: accessible_object.path.as_bytes(),
            interface: INTERFACE_ORG_A11Y_ATSPI_COMPONENT,
            member: METHOD_ORG_A11Y_ATSPI_COMPONENT_GET_SIZE,
            signature: b"",
        },
        |_| Ok(()),
        |correspondence| {
            let type_incorrect = || ErrorSession::TypeUnexpected("GetSize");
            if correspondence
                .masthead()
                .data_fields
                .signature_body()
                .bytes()
                != b"ii"
            {
                return Err(type_incorrect());
            }
            let mut message_body = correspondence.message_body();
            let (width, high) = read_response_org_a11y_atspi_component_get_size(&mut message_body)?;
            if message_body.remaining() != 0 {
                return Err(type_incorrect());
            }
            let width = u32::try_from(width).map_err(|_| type_incorrect())?;
            let high = u32::try_from(high).map_err(|_| type_incorrect())?;
            Ok(SizeComponent { width, high })
        },
    )
}
