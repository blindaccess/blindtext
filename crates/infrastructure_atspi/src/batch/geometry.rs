use infrastructure_dbus::{ErrorCable, Writer};

use crate::generated::requests::{
    write_request_org_a11y_atspi_text_get_bounded_ranges,
    write_request_org_a11y_atspi_text_get_offset_at_point,
    write_request_org_a11y_atspi_text_get_range_extents,
};

const WINDOW: u32 = 1;
const INCLUDE_ENDPOINTS: u32 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgumentsGeometry {
    Pane,
    Point {
        x: i32,
        y: i32,
    },
    Segment {
        startup_state: i32,
        end_point: i32,
    },
    LimitsText {
        x: i32,
        y: i32,
        width: i32,
        high: i32,
    },
}

impl ArgumentsGeometry {
    pub(super) const fn signature(self) -> &'static [u8] {
        match self {
            Self::Pane => b"u",
            Self::Point { .. } | Self::Segment { .. } => b"iiu",
            Self::LimitsText { .. } => b"iiiiuuu",
        }
    }

    pub(super) fn author(self, output_writer: &mut Writer<'_>) -> Result<(), ErrorCable> {
        match self {
            Self::Pane => output_writer.write_u32(WINDOW),
            Self::Point { x, y } => {
                write_request_org_a11y_atspi_text_get_offset_at_point(output_writer, x, y, WINDOW)
            }
            Self::Segment {
                startup_state,
                end_point,
            } => write_request_org_a11y_atspi_text_get_range_extents(
                output_writer,
                startup_state,
                end_point,
                WINDOW,
            ),
            Self::LimitsText { x, y, width, high } => {
                write_request_org_a11y_atspi_text_get_bounded_ranges(
                    output_writer,
                    x,
                    y,
                    width,
                    high,
                    WINDOW,
                    INCLUDE_ENDPOINTS,
                    INCLUDE_ENDPOINTS,
                )
            }
        }
    }
}
