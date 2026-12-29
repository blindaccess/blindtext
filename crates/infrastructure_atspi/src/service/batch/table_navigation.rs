//! Point position and target queries for table navigation.

use domain::{TableCellSpan, TablePosition, TextFixed};
use infrastructure_dbus::{MessageText, Reader};

use crate::batch::ArgumentsBatch;
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_TABLE, INTERFACE_ORG_A11Y_ATSPI_TABLE_CELL,
    METHOD_ORG_A11Y_ATSPI_TABLE_CELL_GET_ROW_COLUMN_SPAN,
    METHOD_ORG_A11Y_ATSPI_TABLE_GET_ACCESSIBLE_AT,
};
use crate::generated::responses::read_response_org_a11y_atspi_table_cell_get_row_column_span;
use crate::input_event::ReferenceObject;
use crate::service::{ErrorService, ServiceMirror};

use super::CAPACITY_REFERENCE;
use super::hyperlink::read_path;
use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual};

#[derive(Clone, Copy)]
pub enum TableNavigationQuery {
    ReadCellPosition,
    CellAt(TablePosition),
}

pub enum TableNavigationReply {
    Pending,
    Position(TableCellSpan),
    CellFound,
    /// The table has no cell there.
    Missing,
    Unavailable,
}

pub struct RequestTableNavigation {
    inner: RequestIndividual,
    query: TableNavigationQuery,
}

impl Default for RequestTableNavigation {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestTableNavigation {
    /// Prepares the query buffers.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: RequestIndividual::new(),
            query: TableNavigationQuery::ReadCellPosition,
        }
    }
}

impl TableNavigationQuery {
    // Forms the request for the cell or for the table that contains it.
    fn method(self) -> MethodIndividual<'static> {
        match self {
            Self::ReadCellPosition => MethodIndividual {
                interface: INTERFACE_ORG_A11Y_ATSPI_TABLE_CELL,
                member: METHOD_ORG_A11Y_ATSPI_TABLE_CELL_GET_ROW_COLUMN_SPAN,
                call_arguments: ArgumentsBatch::NothingSelected,
            },
            Self::CellAt(position) => {
                let (row, column) = position.coordinates();
                MethodIndividual {
                    interface: INTERFACE_ORG_A11Y_ATSPI_TABLE,
                    member: METHOD_ORG_A11Y_ATSPI_TABLE_GET_ACCESSIBLE_AT,
                    call_arguments: ArgumentsBatch::RangeText(row, column),
                }
            }
        }
    }
}

// Verifies the signature and rejects invalid positions and extents; at-spi2-atk omits the boolean.
fn cell_span(message: &MessageText<'_>) -> Option<TableCellSpan> {
    let mut body = message.message_body();
    let (valid, row, column, rows, columns) =
        match message.masthead().data_fields.signature_body().bytes() {
            b"biiii" => {
                read_response_org_a11y_atspi_table_cell_get_row_column_span(&mut body).ok()?
            }
            b"iiii" => read_span_without_flag(&mut body)?,
            _ => return None,
        };
    if !valid || body.remaining() != 0 {
        return None;
    }
    TableCellSpan::new(TablePosition::new(row, column)?, rows, columns)
}

// Reads the four integers of at-spi2-atk as a valid reply.
fn read_span_without_flag(body: &mut Reader<'_>) -> Option<(bool, i32, i32, i32, i32)> {
    Some((
        true,
        body.read_i32().ok()?,
        body.read_i32().ok()?,
        body.read_i32().ok()?,
        body.read_i32().ok()?,
    ))
}

impl ServiceMirror {
    /// Starts an individual query to a cell or to its table.
    /// # Errors
    /// The send failed or the application stopped being available.
    pub fn start_table_navigation(
        &mut self,
        request: &mut RequestTableNavigation,
        target: ReferenceObject<'_>,
        query: TableNavigationQuery,
    ) -> Result<(), ErrorService> {
        self.send_individual(&mut request.inner, target, query.method())?;
        request.query = query;
        Ok(())
    }

    /// Collects the requested position or reference.
    /// # Errors
    /// The provider disconnected while its reply was awaited.
    pub fn advance_table_navigation(
        &mut self,
        request: &mut RequestTableNavigation,
        bus: &str,
        path: &mut TextFixed<CAPACITY_REFERENCE>,
    ) -> Result<TableNavigationReply, ErrorService> {
        let query = request.query;
        let outcome = self.advance_individual(&mut request.inner, |message| match query {
            TableNavigationQuery::ReadCellPosition => cell_span(message).map_or(
                TableNavigationReply::Unavailable,
                TableNavigationReply::Position,
            ),
            TableNavigationQuery::CellAt(_) => match read_path(message, bus, path) {
                Some(true) => TableNavigationReply::CellFound,
                Some(false) => TableNavigationReply::Missing,
                None => TableNavigationReply::Unavailable,
            },
        })?;
        Ok(match outcome {
            EndIndividual::InProgress => TableNavigationReply::Pending,
            EndIndividual::Response(reply) => reply,
            EndIndividual::Unsuccessful
                if matches!(query, TableNavigationQuery::CellAt(_))
                    && request.inner.is_refused() =>
            {
                TableNavigationReply::Missing
            }
            EndIndividual::Unsuccessful => TableNavigationReply::Unavailable,
        })
    }

    /// Discards a table query replaced by a new shortcut.
    pub fn cancel_table_navigation(&mut self, request: &mut RequestTableNavigation) {
        self.cancel_individual(&mut request.inner);
    }
}
