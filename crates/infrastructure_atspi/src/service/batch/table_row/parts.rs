//! Reads what is inside a cell without a name: its first paragraph, or the cells that GTK puts there, such
//! as an icon and its text.

use crate::batch::Query;
use crate::service::ServiceMirror;

use super::super::individual_query::{EndIndividual, role_of};
use super::super::related_name::copy_name;
use super::{CELL_BYTES, RequestTableRow, Stage};
use application_layer::queries::{ChildQueries, Reply, TextQueries};
use domain::{ReferenceObject, Role, TextFixed};

/// Children of a cell that are asked until one has a name.
const MAXIMUM_PARTS: i32 = 8;

impl RequestTableRow {
    // Where the reading is, which changes with each answer.
    pub(super) const fn place(&self) -> (Stage, i32, i32) {
        (self.stage, self.column, self.part)
    }

    /// How many answers have come, which tells whether the application goes on answering.
    #[must_use]
    pub(in crate::service) const fn answers(&self) -> u32 {
        self.answers
    }
}

impl ServiceMirror {
    // Ask for the text once the paragraph is known not to be a password.
    pub(super) fn advance_cell_role(&mut self, request: &mut RequestTableRow) -> Stage {
        let role = match self.advance_individual(&mut request.request, role_of) {
            Ok(EndIndividual::InProgress) => return Stage::Role,
            Ok(EndIndividual::Response(role)) => role,
            _ => Role::Unknown,
        };
        if role == Role::SpreadsheetCell {
            return self.ask_cell_part(request);
        }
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
    pub(super) fn may_be_protected_paragraph(&self, request: &RequestTableRow) -> bool {
        let (bus, path) = (request.bus.as_str(), request.paragraph.as_str());
        self.may_be_protected_cell(request)
            || self
                .mirror
                .may_be_protected(request.request.question, bus, path)
    }

    // Say the text of the paragraph in place of the name of the cell.
    pub(super) fn advance_cell_content(&mut self, request: &mut RequestTableRow) -> Stage {
        let mut text = TextFixed::<CELL_BYTES>::new();
        match self.advance_text(&mut request.content, &mut text) {
            Ok(Reply::Pending) => return Stage::Content,
            Ok(Reply::Ready(())) if !self.may_be_protected_paragraph(request) => {
                (request.cell, request.is_missing) = (text, false);
                request.paragraph_role = Some(request.request.question);
            }
            _ => request.is_missing = true,
        }
        request.add_cell();
        self.next_row_cell(request)
    }

    // Ask for the name of a part whose role has just been read.
    pub(super) fn ask_cell_part(&mut self, request: &mut RequestTableRow) -> Stage {
        let (bus, path) = (request.bus, request.paragraph);
        request.paragraph_role = Some(request.request.question);
        let name = Query::TokenName;
        if !self.is_part_private(request)
            && self
                .start_individual(&mut request.request, bus.as_str(), path.as_str(), name)
                .is_ok()
        {
            return Stage::Part;
        }
        self.leave_cell_parts(request)
    }

    // Keep the first name, or go on with the next part.
    pub(super) fn advance_cell_part(&mut self, request: &mut RequestTableRow) -> Stage {
        let cell = &mut request.cell;
        match self.advance_individual(&mut request.request, |message| copy_name(message, cell)) {
            Ok(EndIndividual::InProgress) => return Stage::Part,
            Ok(EndIndividual::Response(true)) if !self.is_part_private(request) => {}
            _ => return self.leave_cell_parts(request),
        }
        request.part += 1;
        let cell = ReferenceObject {
            sender: request.bus.as_str(),
            file_path: request.cell_path.as_str(),
        };
        if request.cell.as_str().trim().is_empty() {
            if request.part < MAXIMUM_PARTS
                && self
                    .start_object_child(&mut request.child, cell, request.part)
                    .is_ok()
            {
                return Stage::Child;
            }
            // the words may be in a part that is not asked
            request.is_missing = true;
        }
        request.add_cell();
        self.next_row_cell(request)
    }

    // The parts did not come, or cannot be told: the row says that it has more.
    fn leave_cell_parts(&mut self, request: &mut RequestTableRow) -> Stage {
        request.cell.clear();
        request.is_missing = true;
        request.add_cell();
        self.next_row_cell(request)
    }

    // Tell whether the part or its cell may be private since they were asked.
    fn is_part_private(&self, request: &RequestTableRow) -> bool {
        let (bus, path) = (request.bus.as_str(), request.paragraph.as_str());
        self.may_be_protected_cell(request)
            || request
                .paragraph_role
                .is_none_or(|question| self.mirror.may_be_protected(question, bus, path))
    }
}
