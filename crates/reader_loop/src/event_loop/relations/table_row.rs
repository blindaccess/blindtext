//! Names a cell of a GTK list after its whole row, which is what the user moves through.
//!
//! GTK gives the focus to one cell, often without a name or with the least useful one, such as the
//! size of a file, while the row is what is selected.

use crate::applications::AppQueries;
use crate::applications::RequestTableNavigation;
use crate::applications::RequestTableRow;
use accessible_mirror::{Mirror, ViewObject};
use application_layer::queries::{
    AskedTableRow, CellQueries, TableNavigationQuery, TableNavigationReply, TableRowQueries,
};
use domain::{ObjectAddress, ObjectId, ReferenceObject, Role, TextFixed};

use super::super::CAPACITY_REFERENCE;
use super::TextContent;
use std::fmt::Write as _;

/// A cell whose row is told, and its table.
pub(super) struct RowCell {
    cell: ObjectAddress,
    table: ObjectAddress,
}

enum Stage {
    Idle,
    /// Which row the cell is in.
    Position,
    Row,
}

pub(super) struct TableRowName {
    position: RequestTableNavigation,
    row: Box<RequestTableRow>,
    table: Option<ObjectAddress>,
    stage: Stage,
    /// The row was left before all its cells came.
    is_unfinished: bool,
}

impl TableRowName {
    pub(super) fn new() -> Self {
        Self {
            position: RequestTableNavigation::default(),
            row: Box::new(RequestTableRow::default()),
            table: None,
            stage: Stage::Idle,
            is_unfinished: false,
        }
    }

    // Ask where the cell is, and tell whether the question was sent.
    pub(super) fn launch(&mut self, service: &mut AppQueries, place: &RowCell) -> bool {
        self.cancel(service);
        self.is_unfinished = false;
        let query = TableNavigationQuery::ReadCellPosition;
        let sent =
            service.start_table_navigation(&mut self.position, place.cell.as_reference(), query);
        self.table = Some(place.table);
        if sent.is_ok() {
            self.stage = Stage::Position;
        }
        sent.is_ok()
    }

    // Read the position and then the row. Tells whether there is nothing more to wait for.
    pub(super) fn move_ahead(&mut self, service: &mut AppQueries, name: &mut TextContent) -> bool {
        match self.stage {
            Stage::Idle => return true,
            Stage::Position => self.follow_position(service),
            Stage::Row => {}
        }
        if matches!(self.stage, Stage::Row) && service.advance_table_row(&mut self.row) {
            self.copy_row(name);
            self.stage = Stage::Idle;
        }
        matches!(self.stage, Stage::Idle)
    }

    fn follow_position(&mut self, service: &mut AppQueries) {
        let Some(table) = self.table else {
            self.stage = Stage::Idle;
            return;
        };
        let mut path = TextFixed::<CAPACITY_REFERENCE>::new();
        let reference = table.as_reference();
        let reply =
            service.advance_table_navigation(&mut self.position, reference.sender, &mut path);
        self.stage = match reply {
            Ok(TableNavigationReply::Pending) => Stage::Position,
            Ok(TableNavigationReply::Position(span)) => {
                let (row, _) = span.origin().coordinates();
                service.start_table_row(&mut self.row, reference, row);
                Stage::Row
            }
            _ => Stage::Idle,
        };
    }

    // Give the text again without the cells that may be private by now.
    pub(super) fn leave_private(&mut self, service: &AppQueries, name: &mut TextContent) {
        service.join_public_cells(&mut self.row);
        self.copy_row(name);
    }

    // Take the text of the row, and whether it has more than that.
    fn copy_row(&self, name: &mut TextContent) {
        name.clear();
        let _ = name.write_str(self.row.text());
        if self.row.is_cut() || self.is_unfinished {
            name.note_missing();
        }
    }

    // Give the cells that came before the time was over. While the place of the cell is asked, the row is
    // still the one of before.
    pub(super) fn take_unfinished(&mut self, service: &AppQueries, name: &mut TextContent) {
        if matches!(self.stage, Stage::Row) {
            self.is_unfinished = true;
            self.leave_private(service, name);
        }
    }

    pub(super) const fn is_reading(&self) -> bool {
        !matches!(self.stage, Stage::Idle)
    }

    // How many answers have come of this row.
    pub(super) fn answers(&self) -> u32 {
        let has_position = u32::from(!matches!(self.stage, Stage::Position));
        self.row.answers().wrapping_add(has_position)
    }

    pub(super) fn cancel(&mut self, service: &mut AppQueries) {
        match self.stage {
            Stage::Idle => {}
            Stage::Position => service.cancel_table_navigation(&mut self.position),
            Stage::Row => service.cancel_table_row(&mut self.row),
        }
        self.stage = Stage::Idle;
    }
}

// The cell of a GTK list that is told by its row. The toolkit of GTK 4 has another name, and gives
// the focus to the row itself.
pub(super) fn row_cell(service: &AppQueries, bus: &str, view: &ViewObject<'_>) -> Option<RowCell> {
    if view.role != Role::SpreadsheetCell {
        return None;
    }
    let toolkit = service.label_of(bus).and_then(|label| label.toolkit());
    (toolkit == Some("gtk")).then(|| place_of(service.mirror(), view.id))?
}

// Climb from the cell to its table. A cell with an icon and a text has one more cell for each.
fn place_of(mirror: &Mirror, focus: ObjectId) -> Option<RowCell> {
    let mut cell = focus;
    for _ in 0..3 {
        let parent = mirror.accessible_object(cell)?.parent_node?;
        match mirror.accessible_object(parent)?.role {
            Role::SpreadsheetCell => cell = parent,
            Role::Grid | Role::TableInTree => {
                return Some(RowCell {
                    cell: destination_of(mirror, cell)?,
                    table: destination_of(mirror, parent)?,
                });
            }
            _ => return None,
        }
    }
    None
}

fn destination_of(mirror: &Mirror, object: ObjectId) -> Option<ObjectAddress> {
    let (sender, path) = mirror.reference(object)?;
    ObjectAddress::from_reference(ReferenceObject { sender, path })
}

#[cfg(test)]
mod tests {
    use accessible_mirror::{LimitsMirror, interfaces::Interfaces};
    use domain::StateSet;

    use super::*;

    const SENDER: &str = ":1.7";

    // The row belongs to the cell of the table, although the focus is in the text inside it.
    #[test]
    fn a_nested_cell_is_in_the_row_of_its_container() {
        let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
        mirror.register_application(SENDER).unwrap();
        for (path, parent, role) in [
            ("/list", "/window", Role::TableInTree),
            ("/cell", "/list", Role::SpreadsheetCell),
            ("/text", "/cell", Role::SpreadsheetCell),
            ("/lone", "/panel", Role::SpreadsheetCell),
            ("/panel", "/window", Role::Panel),
        ] {
            let mut object = mirror.edit(SENDER, path).unwrap();
            object.index_card("", "", 0, Some((SENDER, parent)));
            object.role(role.number());
            object.states(StateSet::default());
            object.interfaces(Interfaces::default());
        }
        let place = |path| place_of(&mirror, mirror.id_of(SENDER, path).unwrap());
        for path in ["/cell", "/text"] {
            let place = place(path).unwrap();
            assert_eq!(place.cell.as_reference().path, "/cell");
            assert_eq!(place.table.as_reference().path, "/list");
        }
        assert!(place("/lone").is_none());
    }
}
