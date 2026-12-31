//! Diagnostic queries with coordinates relative to the window.

use domain::ReferenceObject;
use infrastructure_dbus::Alignment;

use crate::batch::reference;
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_COMPONENT, METHOD_ORG_A11Y_ATSPI_COMPONENT_GET_ACCESSIBLE_AT_POINT,
    METHOD_ORG_A11Y_ATSPI_COMPONENT_GET_EXTENTS, METHOD_ORG_A11Y_ATSPI_COMPONENT_GET_LAYER,
};
use crate::session::{Call, ErrorSession, SessionBus};

const COORDINATES_OF_WINDOW: u32 = 1;

/// Point in pixels relative to a window's origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PointWindow {
    pub x: i32,
    pub y: i32,
}

/// Layers comparable within the same window, from back to front.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ComponentLayer {
    Background,
    Canvas,
    Mdi,
    Control,
    Popup,
    Overlaid,
}

/// Reads the layer. A top-level window has no comparable local order.
///
/// # Errors
/// The query failed, or the reply does not contain a valid layer of the protocol.
pub fn read_layer(
    bus: &mut SessionBus,
    accessible_object: ReferenceObject<'_>,
) -> Result<Option<ComponentLayer>, ErrorSession> {
    bus.invoke(
        Call {
            destination: Some(accessible_object.sender),
            file_path: accessible_object.path.as_bytes(),
            interface: INTERFACE_ORG_A11Y_ATSPI_COMPONENT,
            member: METHOD_ORG_A11Y_ATSPI_COMPONENT_GET_LAYER,
            signature: b"",
        },
        |_| Ok(()),
        |correspondence| {
            let incorrect = ErrorSession::TypeUnexpected("GetLayer");
            if correspondence
                .masthead()
                .data_fields
                .signature_body()
                .bytes()
                != b"u"
            {
                return Err(incorrect);
            }
            let mut message_body = correspondence.message_body();
            let layer = message_body.read_u32()?;
            if message_body.remaining() != 0 {
                return Err(incorrect);
            }
            let layers = [
                None,
                Some(ComponentLayer::Background),
                Some(ComponentLayer::Canvas),
                Some(ComponentLayer::Control),
                Some(ComponentLayer::Mdi),
                Some(ComponentLayer::Popup),
                Some(ComponentLayer::Overlaid),
                None,
            ];
            let item_index =
                usize::try_from(layer).map_err(|_| ErrorSession::TypeUnexpected("GetLayer"))?;
            layers.get(item_index).copied().ok_or(incorrect)
        },
    )
}

/// Reads the center of the object's box if the box has an area and the point is representable.
///
/// # Errors
/// The query failed, or the reply does not have the declared shape of a rectangle.
pub fn read_center(
    bus: &mut SessionBus,
    accessible_object: ReferenceObject<'_>,
) -> Result<Option<PointWindow>, ErrorSession> {
    bus.invoke(
        Call {
            destination: Some(accessible_object.sender),
            file_path: accessible_object.path.as_bytes(),
            interface: INTERFACE_ORG_A11Y_ATSPI_COMPONENT,
            member: METHOD_ORG_A11Y_ATSPI_COMPONENT_GET_EXTENTS,
            signature: b"u",
        },
        |output_writer| output_writer.write_u32(COORDINATES_OF_WINDOW),
        |correspondence| {
            let incorrect = ErrorSession::TypeUnexpected("GetExtents");
            if correspondence
                .masthead()
                .data_fields
                .signature_body()
                .bytes()
                != b"(iiii)"
            {
                return Err(incorrect);
            }
            let mut message_body = correspondence.message_body();
            message_body.line_up(Alignment::Eight)?;
            let x = message_body.read_i32()?;
            let y = message_body.read_i32()?;
            let width = message_body.read_i32()?;
            let high = message_body.read_i32()?;
            if message_body.remaining() != 0 {
                return Err(incorrect);
            }
            Ok(center(x, y, width, high))
        },
    )
}

fn center(x: i32, y: i32, width: i32, high: i32) -> Option<PointWindow> {
    if width <= 0 || high <= 0 {
        return None;
    }
    Some(PointWindow {
        x: x.checked_add(width / 2)?,
        y: y.checked_add(high / 2)?,
    })
}

/// Reads the path of this application's object that the provider finds at the point.
///
/// # Errors
/// The query failed, or the provider returned a reply with an unexpected shape.
pub fn read_path_in_point(
    bus: &mut SessionBus,
    accessible_object: ReferenceObject<'_>,
    point: PointWindow,
) -> Result<Option<String>, ErrorSession> {
    bus.invoke(
        Call {
            destination: Some(accessible_object.sender),
            file_path: accessible_object.path.as_bytes(),
            interface: INTERFACE_ORG_A11Y_ATSPI_COMPONENT,
            member: METHOD_ORG_A11Y_ATSPI_COMPONENT_GET_ACCESSIBLE_AT_POINT,
            signature: b"iiu",
        },
        |output_writer| {
            output_writer.write_i32(point.x)?;
            output_writer.write_i32(point.y)?;
            output_writer.write_u32(COORDINATES_OF_WINDOW)
        },
        |correspondence| {
            let incorrect = ErrorSession::TypeUnexpected("GetAccessibleAtPoint");
            if correspondence
                .masthead()
                .data_fields
                .signature_body()
                .bytes()
                != b"(so)"
            {
                return Err(incorrect);
            }
            let input_value = correspondence.input_values().next().ok_or(incorrect)??;
            let (sender, file_path) = reference(input_value)
                .ok_or(ErrorSession::TypeUnexpected("GetAccessibleAtPoint"))?;
            if sender != accessible_object.sender || file_path == "/org/a11y/atspi/null" {
                return Ok(None);
            }
            Ok(Some(file_path.to_owned()))
        },
    )
}
