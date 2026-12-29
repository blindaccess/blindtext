//! Row and column headers when the table publishes its objects.

use std::time::{Duration, Instant};

use domain::{TablePosition, TextFixed};

use crate::batch::{ArgumentsBatch, Query};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_TABLE, METHOD_ORG_A11Y_ATSPI_TABLE_GET_ACCESSIBLE_AT,
    METHOD_ORG_A11Y_ATSPI_TABLE_GET_COLUMN_HEADER, METHOD_ORG_A11Y_ATSPI_TABLE_GET_ROW_HEADER,
};
use crate::input_event::ReferenceObject;
use crate::service::ServiceMirror;

use super::CAPACITY_REFERENCE;
use super::hyperlink::read_path;
use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual, read_role};
use super::related_name::copy_name;

/// Longest time to ask for a header that had no room.
const PATIENCE: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Reference,
    Role,
    Name,
    End,
}

struct Header {
    request: RequestIndividual,
    /// What gives the cell of the header.
    method: MethodIndividual<'static>,
    /// The cell whose name is the header.
    path: TextFixed<CAPACITY_REFERENCE>,
    label: TextFixed<256>,
    stage: Stage,
    /// The question had no room, so it is asked again.
    is_unsent: bool,
    /// The header may exist, but it was not possible to read it.
    is_missing: bool,
    limit: Instant,
}

impl Header {
    // Each header progresses independently.
    fn new() -> Self {
        Self {
            request: RequestIndividual::new(),
            method: header_method(METHOD_ORG_A11Y_ATSPI_TABLE_GET_ROW_HEADER, 0, None),
            path: TextFixed::new(),
            label: TextFixed::new(),
            stage: Stage::End,
            is_unsent: false,
            is_missing: false,
            limit: Instant::now(),
        }
    }

    // End without a header, although there may be one.
    const fn miss(&mut self) -> Stage {
        self.is_missing = true;
        Stage::End
    }

    const fn is_cut(&self) -> bool {
        !self.is_missing && self.label.trimmed()
    }

    fn name(&self) -> Option<&str> {
        (!self.is_missing).then_some(self.label.as_str())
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

impl Default for RequestTableHeaders {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestTableHeaders {
    /// Reserves one request for each direction of the table.
    #[must_use]
    pub fn new() -> Self {
        Self {
            row: Header::new(),
            column: Header::new(),
        }
    }

    /// Name of the row header, which is empty if the table has none. Nothing if it was not read.
    #[must_use]
    pub fn row(&self) -> Option<&str> {
        self.row.name()
    }

    /// Name of the column header, which is empty if the table has none. Nothing if it was not read.
    #[must_use]
    pub fn column(&self) -> Option<&str> {
        self.column.name()
    }

    /// Whether some name is longer than what was kept of it.
    #[must_use]
    pub const fn is_cut(&self) -> bool {
        self.row.is_cut() || self.column.is_cut()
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

    // Asks for a cell without leaving data from a previous query.
    fn start_header(
        &mut self,
        header: &mut Header,
        table: ReferenceObject<'_>,
        method: MethodIndividual<'static>,
    ) {
        header.label.clear();
        header.path.clear();
        header.method = method;
        header.is_missing = false;
        header.limit = Instant::now() + PATIENCE;
        header.stage = Stage::Reference;
        self.ask_header(header, table);
    }

    // Sends the question of the stage, or leaves it for when there is room.
    fn ask_header(&mut self, header: &mut Header, table: ReferenceObject<'_>) {
        let cell = ReferenceObject {
            sender: table.sender,
            file_path: header.path.as_str(),
        };
        let request = &mut header.request;
        let sent = match header.stage {
            Stage::Reference => self.send_individual(request, table, header.method),
            Stage::Role => self.start_kept_individual(request, cell, Query::Role),
            Stage::Name => {
                self.start_individual(request, cell.sender, cell.file_path, Query::TokenName)
            }
            Stage::End => Ok(()),
        };
        header.is_unsent = sent.is_err();
    }

    /// Returns whether the two queries have already finished.
    pub fn advance_table_headers(
        &mut self,
        request: &mut RequestTableHeaders,
        table: ReferenceObject<'_>,
    ) -> bool {
        self.advance_header(&mut request.row, table);
        self.advance_header(&mut request.column, table);
        if (request.row.stage, request.column.stage) != (Stage::End, Stage::End) {
            return false;
        }
        // the first one that came may have changed while the other one was asked
        for header in [&mut request.row, &mut request.column] {
            let (question, path) = (header.request.question, header.path.as_str());
            if !header.label.is_empty()
                && self.mirror.took_private_role(question, table.sender, path)
            {
                header.label.clear();
            }
        }
        true
    }

    // Follows each reference until its name, without blocking.
    fn advance_header(&mut self, header: &mut Header, table: ReferenceObject<'_>) {
        if header.stage == Stage::End {
            return;
        }
        if header.is_unsent {
            if Instant::now() > header.limit {
                header.stage = header.miss();
            } else {
                self.ask_header(header, table);
            }
            return;
        }
        let bus = table.sender;
        let next = match header.stage {
            Stage::Reference => self.advance_header_reference(header, bus),
            Stage::Role => self.advance_header_role(header, bus),
            Stage::Name => self.advance_header_name(header, bus),
            Stage::End => Stage::End,
        };
        if next != header.stage {
            header.stage = next;
            self.ask_header(header, table);
        }
    }

    // Takes the cell, only for a reference from the same application.
    fn advance_header_reference(&mut self, header: &mut Header, bus: &str) -> Stage {
        let path = &mut header.path;
        let result =
            self.advance_individual(&mut header.request, |reply| read_path(reply, bus, path));
        match result {
            Ok(EndIndividual::InProgress) => Stage::Reference,
            Ok(EndIndividual::Response(Some(true))) => Stage::Role,
            Ok(EndIndividual::Response(Some(false))) => Stage::End,
            Ok(EndIndividual::Unsuccessful) if header.request.is_refused() => Stage::End,
            _ => header.miss(),
        }
    }

    // Goes on to the name once the cell is known to be public.
    fn advance_header_role(&mut self, header: &mut Header, bus: &str) -> Stage {
        let role = match self.advance_individual(&mut header.request, read_role) {
            Ok(EndIndividual::InProgress) => return Stage::Role,
            Ok(EndIndividual::Response(Some(role))) => role,
            _ => return header.miss(),
        };
        let (question, path) = (header.request.question, header.path.as_str());
        // a private cell is left out on purpose
        if role.is_private() || self.mirror.may_be_protected(question, bus, path) {
            Stage::End
        } else {
            Stage::Name
        }
    }

    // Keeps the name, unless the cell became private while it was asked.
    fn advance_header_name(&mut self, header: &mut Header, bus: &str) -> Stage {
        let label = &mut header.label;
        let result = self.advance_individual(&mut header.request, |reply| copy_name(reply, label));
        let (question, path) = (header.request.question, header.path.as_str());
        if matches!(result, Ok(EndIndividual::InProgress)) {
            return Stage::Name;
        }
        if self.mirror.may_be_protected(question, bus, path) {
            header.label.clear();
        } else if !matches!(result, Ok(EndIndividual::Response(true))) {
            return header.miss();
        }
        // half a number would look like another one
        header.label.drop_cut_word();
        Stage::End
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
