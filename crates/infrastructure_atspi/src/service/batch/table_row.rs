//! Names of all the cells of a row, requested one after another.

use domain::{Role, TextFixed, is_cell_coordinate};

use crate::batch::{ArgumentsBatch, INTERFACE_PROPERTIES, METHOD_PROPERTIES_GET, Query};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_TABLE, METHOD_ORG_A11Y_ATSPI_TABLE_GET_ACCESSIBLE_AT,
    PROPERTY_ORG_A11Y_ATSPI_TABLE_NCOLUMNS,
};
use crate::generated::properties::read_property_org_a11y_atspi_table_ncolumns;
use crate::input_event::ReferenceObject;
use crate::mirror::Question;
use crate::service::ServiceMirror;

use super::CAPACITY_REFERENCE;
use super::hyperlink::read_path;
use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual, role_of};
use super::object_child::{ObjectChildReply, RequestObjectChild};
use super::related_name::copy_name;
use super::spoken_text::{RequestText, StateText};

mod read_cells;

use read_cells::ReadCell;

const MAXIMUM_COLUMNS: i32 = 32;
const ROW_BYTES: usize = 2048;
const CELL_BYTES: usize = 256;

#[derive(Clone, Copy)]
enum Stage {
    Columns,
    Cell,
    /// What the cell is, before anything of it is read.
    CellRole,
    Name,
    /// The first paragraph of a cell that is named by its coordinate, its role and its text.
    Child,
    Role,
    Content,
    End,
}

pub struct RequestTableRow {
    request: RequestIndividual,
    bus: TextFixed<256>,
    table: TextFixed<CAPACITY_REFERENCE>,
    row: i32,
    column: i32,
    columns: i32,
    /// More columns than one row can say.
    more_columns: bool,
    /// A cell whose text did not fit, or that did not come.
    cut_cell: bool,
    cell_path: TextFixed<CAPACITY_REFERENCE>,
    /// The question that gave the role of the cell.
    cell_role: Question,
    paragraph: TextFixed<CAPACITY_REFERENCE>,
    child: RequestObjectChild,
    content: RequestText,
    cell: TextFixed<CELL_BYTES>,
    /// What the cell says did not come, so what is known of it is not all.
    is_missing: bool,
    /// The question about the paragraph that gave the text of the cell, if it was one.
    paragraph_role: Option<Question>,
    read: Vec<ReadCell>,
    text: TextFixed<ROW_BYTES>,
    stage: Stage,
}

impl RequestTableRow {
    /// Reserves the buffers of a row read.
    #[must_use]
    pub fn new_item() -> Self {
        Self {
            request: RequestIndividual::new_item(),
            bus: TextFixed::new_item(),
            table: TextFixed::new_item(),
            row: 0,
            column: 0,
            columns: 0,
            more_columns: false,
            cut_cell: false,
            cell_path: TextFixed::new_item(),
            cell_role: Question::default(),
            paragraph: TextFixed::new_item(),
            child: RequestObjectChild::new_item(),
            content: RequestText::new_item(),
            cell: TextFixed::new_item(),
            is_missing: false,
            paragraph_role: None,
            read: Vec::new(),
            text: TextFixed::new_item(),
            stage: Stage::End,
        }
    }

    /// Named cells of the row, separated by commas.
    #[must_use]
    pub fn text(&self) -> &str {
        self.text.as_str()
    }

    /// Whether the row has more than what its text says.
    #[must_use]
    pub const fn is_cut(&self) -> bool {
        self.more_columns || self.cut_cell || self.text.trimmed()
    }
}

impl ServiceMirror {
    /// Requests the number of columns before walking the row.
    pub fn start_table_row(
        &mut self,
        request: &mut RequestTableRow,
        table: ReferenceObject<'_>,
        row: i32,
    ) {
        request.text.clear();
        request.read.clear();
        request.cut_cell = false;
        (request.is_missing, request.paragraph_role) = (false, None);
        request.bus.clear();
        request.table.clear();
        let _ = std::fmt::Write::write_str(&mut request.bus, table.sender);
        let _ = std::fmt::Write::write_str(&mut request.table, table.file_path);
        let copied = !request.bus.trimmed() && !request.table.trimmed();
        request.row = row;
        request.column = 0;
        let method = MethodIndividual {
            interface: INTERFACE_PROPERTIES,
            member: METHOD_PROPERTIES_GET,
            call_arguments: ArgumentsBatch::TwoTexts(
                INTERFACE_ORG_A11Y_ATSPI_TABLE,
                PROPERTY_ORG_A11Y_ATSPI_TABLE_NCOLUMNS,
            ),
        };
        request.stage = if copied
            && self
                .send_individual(&mut request.request, table, method)
                .is_ok()
        {
            Stage::Columns
        } else {
            Stage::End
        };
    }

    /// Returns whether the row has finished being read.
    pub fn advance_table_row(&mut self, request: &mut RequestTableRow) -> bool {
        request.stage = match request.stage {
            Stage::Columns => self.advance_row_columns(request),
            Stage::Cell => self.advance_row_cell(request),
            Stage::CellRole => self.advance_row_cell_role(request),
            Stage::Name => self.advance_row_name(request),
            Stage::Child => self.advance_cell_child(request),
            Stage::Role => self.advance_cell_role(request),
            Stage::Content => self.advance_cell_content(request),
            Stage::End => Stage::End,
        };
        let is_finished = matches!(request.stage, Stage::End);
        if is_finished {
            let bus = request.bus;
            request.join_cells(|question, path| {
                self.mirror.took_private_role(question, bus.as_str(), path)
            });
        }
        is_finished
    }

    // Bounds the row and requests the first cell.
    fn advance_row_columns(&mut self, request: &mut RequestTableRow) -> Stage {
        let reply = self.advance_individual(&mut request.request, |message| {
            let mut body = message.message_body();
            read_property_org_a11y_atspi_table_ncolumns(&mut body)
                .ok()
                .flatten()
        });
        match reply {
            Ok(EndIndividual::InProgress) => Stage::Columns,
            Ok(EndIndividual::Response(Some(columns))) if columns > 0 => {
                request.columns = columns.min(MAXIMUM_COLUMNS);
                request.more_columns = columns > MAXIMUM_COLUMNS;
                self.request_row_cell(request)
            }
            _ => Stage::End,
        }
    }

    // Requests the cell of the current column from the table.
    fn request_row_cell(&mut self, request: &mut RequestTableRow) -> Stage {
        if request.column >= request.columns {
            return Stage::End;
        }
        let method = MethodIndividual {
            interface: INTERFACE_ORG_A11Y_ATSPI_TABLE,
            member: METHOD_ORG_A11Y_ATSPI_TABLE_GET_ACCESSIBLE_AT,
            call_arguments: ArgumentsBatch::RangeText(request.row, request.column),
        };
        let table = ReferenceObject {
            sender: request.bus.as_str(),
            file_path: request.table.as_str(),
        };
        if self
            .send_individual(&mut request.request, table, method)
            .is_ok()
        {
            Stage::Cell
        } else {
            request.cut_cell = true;
            Stage::End
        }
    }

    // Follows the cell's reference to what it is.
    fn advance_row_cell(&mut self, request: &mut RequestTableRow) -> Stage {
        let mut path = TextFixed::<CAPACITY_REFERENCE>::new_item();
        let bus = request.bus;
        let reply = self.advance_individual(&mut request.request, |message| {
            read_path(message, bus.as_str(), &mut path)
        });
        let cell = ReferenceObject {
            sender: bus.as_str(),
            file_path: path.as_str(),
        };
        match reply {
            Ok(EndIndividual::InProgress) => Stage::Cell,
            Ok(EndIndividual::Response(Some(true)))
                if self
                    .start_kept_individual(&mut request.request, cell, Query::Role)
                    .is_ok() =>
            {
                request.cell_path = path;
                request.cell_role = request.request.question;
                Stage::CellRole
            }
            reply => {
                // An empty place of the table is not an answer that is missing.
                request.cut_cell |= !matches!(reply, Ok(EndIndividual::Response(Some(false))));
                self.next_row_cell(request)
            }
        }
    }

    // Asks for the name once the cell is known to be public, which also counts for what is inside.
    fn advance_row_cell_role(&mut self, request: &mut RequestTableRow) -> Stage {
        let role = match self.advance_individual(&mut request.request, role_of) {
            Ok(EndIndividual::InProgress) => return Stage::CellRole,
            Ok(EndIndividual::Response(role)) => role,
            _ => Role::Unknown,
        };
        let (bus, path) = (request.bus, request.cell_path);
        if !role.is_private()
            && !self.may_be_protected_cell(request)
            && self
                .start_individual(
                    &mut request.request,
                    bus.as_str(),
                    path.as_str(),
                    Query::TokenName,
                )
                .is_ok()
        {
            return Stage::Name;
        }
        // A password is left out on purpose, so nothing is missing.
        request.cut_cell |= role != Role::FieldOfPassword;
        self.next_row_cell(request)
    }

    // Tell whether the cell may be private since it was asked.
    fn may_be_protected_cell(&self, request: &RequestTableRow) -> bool {
        let (bus, path) = (request.bus.as_str(), request.cell_path.as_str());
        self.mirror.may_be_protected(request.cell_role, bus, path)
    }

    // Adds the non-empty name and moves to the next column.
    fn advance_row_name(&mut self, request: &mut RequestTableRow) -> Stage {
        let cell = &mut request.cell;
        let reply =
            self.advance_individual(&mut request.request, |message| copy_name(message, cell));
        if matches!(reply, Ok(EndIndividual::InProgress)) {
            return Stage::Name;
        }
        if !matches!(reply, Ok(EndIndividual::Response(true)))
            || self.may_be_protected_cell(request)
        {
            request.cell.clear();
            request.is_missing = true;
        }
        let name = request.cell.as_str().trim();
        let cell = ReferenceObject {
            sender: request.bus.as_str(),
            file_path: request.cell_path.as_str(),
        };
        // Writer keeps the contents of a cell in its first paragraph.
        if name.is_empty() || is_cell_coordinate(name) {
            if self.start_object_child(&mut request.child, cell, 0).is_ok() {
                return Stage::Child;
            }
            request.is_missing = true;
        }
        request.add_cell();
        self.next_row_cell(request)
    }

    // Find the paragraph, or keep the name of the cell.
    fn advance_cell_child(&mut self, request: &mut RequestTableRow) -> Stage {
        let mut path = TextFixed::<CAPACITY_REFERENCE>::new_item();
        let bus = request.bus;
        match self.advance_object_child(&mut request.child, bus.as_str(), &mut path) {
            Ok(ObjectChildReply::Pending) => return Stage::Child,
            Ok(ObjectChildReply::Nothing) => {}
            Ok(ObjectChildReply::Found) => {
                let paragraph = ReferenceObject {
                    sender: bus.as_str(),
                    file_path: path.as_str(),
                };
                if self
                    .start_kept_individual(&mut request.request, paragraph, Query::Role)
                    .is_ok()
                {
                    request.paragraph = path;
                    return Stage::Role;
                }
                request.is_missing = true;
            }
            Ok(ObjectChildReply::Unavailable) | Err(_) => request.is_missing = true,
        }
        request.add_cell();
        self.next_row_cell(request)
    }

    // Ask for the text once the paragraph is known not to be a password.
    fn advance_cell_role(&mut self, request: &mut RequestTableRow) -> Stage {
        let role = match self.advance_individual(&mut request.request, role_of) {
            Ok(EndIndividual::InProgress) => return Stage::Role,
            Ok(EndIndividual::Response(role)) => role,
            _ => Role::Unknown,
        };
        // A password is left out on purpose, so nothing is missing.
        let is_password = role == Role::FieldOfPassword;
        let public = !role.is_private() && !self.may_be_protected_paragraph(request);
        let paragraph = ReferenceObject {
            sender: request.bus.as_str(),
            file_path: request.paragraph.as_str(),
        };
        if public
            && self
                .start_whole_text(&mut request.content, paragraph)
                .is_ok()
        {
            return Stage::Content;
        }
        request.is_missing |= !is_password;
        request.add_cell();
        self.next_row_cell(request)
    }

    // Tell whether the paragraph or its cell may be private since they were asked.
    fn may_be_protected_paragraph(&self, request: &RequestTableRow) -> bool {
        let (bus, path) = (request.bus.as_str(), request.paragraph.as_str());
        self.may_be_protected_cell(request)
            || self
                .mirror
                .may_be_protected(request.request.question, bus, path)
    }

    // Say the text of the paragraph in place of the name of the cell.
    fn advance_cell_content(&mut self, request: &mut RequestTableRow) -> Stage {
        let mut text = TextFixed::<CELL_BYTES>::new_item();
        match self.advance_text(&mut request.content, &mut text) {
            Ok(StateText::InProgress) => return Stage::Content,
            Ok(StateText::Completed) if !self.may_be_protected_paragraph(request) => {
                (request.cell, request.is_missing) = (text, false);
                request.paragraph_role = Some(request.request.question);
            }
            _ => request.is_missing = true,
        }
        request.add_cell();
        self.next_row_cell(request)
    }

    // Advances the column or ends the row.
    fn next_row_cell(&mut self, request: &mut RequestTableRow) -> Stage {
        request.column += 1;
        self.request_row_cell(request)
    }

    /// Withdraws the row read that another shortcut made stale.
    pub fn cancel_table_row(&mut self, request: &mut RequestTableRow) {
        self.cancel_individual(&mut request.request);
        self.cancel_object_child(&mut request.child);
        self.cancel_text(&mut request.content);
        request.stage = Stage::End;
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;

    // A row is cut as soon as one of its cells is, also in the middle of a letter.
    #[test]
    fn a_long_cell_cuts_its_row() {
        let cut = |cells: &[&str]| {
            let mut row = RequestTableRow::new_item();
            for cell in cells {
                row.cell.clear();
                let _ = row.cell.write_str(cell);
                row.add_cell();
            }
            row.join_cells(|_, _| false);
            row.is_cut()
        };
        let whole = "a".repeat(CELL_BYTES);
        assert!(!cut(&[&whole, "end"]));
        assert!(cut(&[&format!("{whole}a"), "end"]));
        assert!(cut(&["start", &format!("{}ñ", &whole[1..]), "end"]));
    }

    // A cell without an answer is told apart from an empty one, and from those that follow it.
    #[test]
    fn a_cell_without_an_answer_cuts_its_row() {
        let mut row = RequestTableRow::new_item();
        row.add_cell();
        assert!(!row.is_cut());
        row.is_missing = true;
        row.add_cell();
        assert!(row.is_cut() && !row.is_missing);
    }
}
