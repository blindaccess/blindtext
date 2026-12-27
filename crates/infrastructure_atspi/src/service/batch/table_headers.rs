//! Row and column headers when the table publishes its objects.

use domain::{TablePosition, TextFixed};

use crate::batch::{ArgumentsBatch, Query};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_TABLE, METHOD_ORG_A11Y_ATSPI_TABLE_GET_ACCESSIBLE_AT,
    METHOD_ORG_A11Y_ATSPI_TABLE_GET_COLUMN_HEADER, METHOD_ORG_A11Y_ATSPI_TABLE_GET_ROW_HEADER,
};
use crate::input_event::ReferenceObject;
use crate::service::ServiceMirror;

use super::CAPACITY_REFERENCE;
use super::hyperlink::copy_path;
use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual};
use super::related_name::copy_name;

#[derive(Clone, Copy)]
enum Stage {
    Reference,
    Name,
    End,
}

struct Header {
    request: RequestIndividual,
    label: TextFixed<256>,
    stage: Stage,
}

impl Header {
    // Each header progresses independently.
    fn new() -> Self {
        Self {
            request: RequestIndividual::new_item(),
            label: TextFixed::new_item(),
            stage: Stage::End,
        }
    }
}

// Requests the pinned cell or, if there is none, the header the table publishes.
fn header_method(
    member: &'static str,
    index: i32,
    fixed: Option<(i32, i32)>,
) -> MethodIndividual<'static> {
    let (member, call_arguments) = match fixed {
        Some((row, column)) => (
            METHOD_ORG_A11Y_ATSPI_TABLE_GET_ACCESSIBLE_AT,
            ArgumentsBatch::RangeText(row, column),
        ),
        None => (member, ArgumentsBatch::Integer(index)),
    };
    MethodIndividual {
        interface: INTERFACE_ORG_A11Y_ATSPI_TABLE,
        member,
        call_arguments,
    }
}

/// Row and column that the user pinned as headers; `None` uses the provider's.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct HeaderSources {
    pub column_headers_row: Option<i32>,
    pub row_headers_column: Option<i32>,
}

pub struct RequestTableHeaders {
    row: Header,
    column: Header,
}

impl RequestTableHeaders {
    /// Reserves one request for each direction of the table.
    #[must_use]
    pub fn new_item() -> Self {
        Self {
            row: Header::new(),
            column: Header::new(),
        }
    }

    /// Name of the row header, if the provider knows it.
    #[must_use]
    pub fn row(&self) -> &str {
        self.row.label.as_str()
    }

    /// Name of the column header, if the provider knows it.
    #[must_use]
    pub fn column(&self) -> &str {
        self.column.label.as_str()
    }
}

impl ServiceMirror {
    /// Requests both headers without waiting for the provider.
    pub fn start_table_headers(
        &mut self,
        request: &mut RequestTableHeaders,
        table: ReferenceObject<'_>,
        position: TablePosition,
        sources: HeaderSources,
    ) {
        let (row, column) = position.coordinates();
        let row_method = header_method(
            METHOD_ORG_A11Y_ATSPI_TABLE_GET_ROW_HEADER,
            row,
            sources.row_headers_column.map(|fixed| (row, fixed)),
        );
        self.start_header(&mut request.row, table, row_method);
        let column_method = header_method(
            METHOD_ORG_A11Y_ATSPI_TABLE_GET_COLUMN_HEADER,
            column,
            sources.column_headers_row.map(|fixed| (fixed, column)),
        );
        self.start_header(&mut request.column, table, column_method);
    }

    // Queues a reference without leaving data from a previous query.
    fn start_header(
        &mut self,
        header: &mut Header,
        table: ReferenceObject<'_>,
        method: MethodIndividual<'_>,
    ) {
        header.label.clear();
        header.stage = if self
            .send_individual(&mut header.request, table, method)
            .is_ok()
        {
            Stage::Reference
        } else {
            Stage::End
        };
    }

    /// Returns whether the two queries have already finished.
    pub fn advance_table_headers(&mut self, request: &mut RequestTableHeaders, bus: &str) -> bool {
        self.advance_header(&mut request.row, bus);
        self.advance_header(&mut request.column, bus);
        matches!(
            (request.row.stage, request.column.stage),
            (Stage::End, Stage::End)
        )
    }

    // Follows each reference until its name, without blocking.
    fn advance_header(&mut self, header: &mut Header, bus: &str) {
        header.stage = match header.stage {
            Stage::Reference => self.advance_header_reference(header, bus),
            Stage::Name => {
                let result = self.advance_individual(&mut header.request, |reply| {
                    copy_name(reply, &mut header.label)
                });
                if matches!(result, Ok(EndIndividual::InProgress)) {
                    Stage::Name
                } else {
                    Stage::End
                }
            }
            Stage::End => Stage::End,
        };
    }

    // Requests the name only for a reference from the same application.
    fn advance_header_reference(&mut self, header: &mut Header, bus: &str) -> Stage {
        let mut path = TextFixed::<CAPACITY_REFERENCE>::new_item();
        let result = self.advance_individual(&mut header.request, |reply| {
            copy_path(reply, bus, &mut path)
        });
        match result {
            Ok(EndIndividual::InProgress) => Stage::Reference,
            Ok(EndIndividual::Response(true))
                if self
                    .start_individual(&mut header.request, bus, path.as_str(), Query::TokenName)
                    .is_ok() =>
            {
                Stage::Name
            }
            _ => Stage::End,
        }
    }

    /// Removes the queries replaced by another shortcut.
    pub fn cancel_table_headers(&mut self, request: &mut RequestTableHeaders) {
        self.cancel_individual(&mut request.row.request);
        self.cancel_individual(&mut request.column.request);
        request.row.stage = Stage::End;
        request.column.stage = Stage::End;
    }
}

#[cfg(test)]
mod tests {
    use super::header_method;
    use crate::batch::ArgumentsBatch;
    use crate::generated::constants::{
        METHOD_ORG_A11Y_ATSPI_TABLE_GET_ACCESSIBLE_AT,
        METHOD_ORG_A11Y_ATSPI_TABLE_GET_COLUMN_HEADER,
    };

    #[test]
    fn asks_the_fixed_cell_instead_of_the_provider_header() {
        let provider = header_method(METHOD_ORG_A11Y_ATSPI_TABLE_GET_COLUMN_HEADER, 2, None);
        assert_eq!(
            provider.member,
            METHOD_ORG_A11Y_ATSPI_TABLE_GET_COLUMN_HEADER
        );
        assert!(matches!(
            provider.call_arguments,
            ArgumentsBatch::Integer(2)
        ));
        let fixed = header_method(
            METHOD_ORG_A11Y_ATSPI_TABLE_GET_COLUMN_HEADER,
            2,
            Some((0, 2)),
        );
        assert_eq!(fixed.member, METHOD_ORG_A11Y_ATSPI_TABLE_GET_ACCESSIBLE_AT);
        assert!(matches!(
            fixed.call_arguments,
            ArgumentsBatch::RangeText(0, 2)
        ));
    }
}
