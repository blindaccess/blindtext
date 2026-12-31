//! Moves the review point across the cells of a table.

mod cell_name;
mod cell_text;
mod headers;
mod row;

use std::fmt::Write as _;

use crate::applications::RequestTableNavigation;
use accessible_mirror::{
    Mirror, ViewObject, interfaces::Interface, navigation_target::HEIGHT_MAXIMUM, option_flags,
};
use application_layer::{
    known_objects::ancestry::safe_view,
    queries::{CellQueries, TableNavigationQuery, TableNavigationReply},
};
use domain::{
    ObjectAddress, ObjectId, ReaderCommand, ReferenceObject, TablePosition, TableStep, TextFixed,
};
use messages::screen_reader::TableNavigationNotice;

use self::cell_name::{CellNaming, RememberedCell};
use self::headers::{FixedHeaders, FixedKind, HeaderVisit};
use self::row::RowReading;
use super::super::super::desk::{Answer, Desk};
use super::{Navigator, REFERENCE_BYTES};

#[derive(Default)]
pub(in super::super) struct TableNavigation {
    active: bool,
    pending: Option<Box<TableVisit>>,
    headers: Option<Box<HeaderVisit>>,
    current: Option<Box<RememberedCell>>,
    naming: Option<Box<CellNaming>>,
    cell_text: Option<Box<cell_text::CellTextLookup>>,
    fixed: Option<FixedHeaders>,
    whole_rows: bool,
    row_reading: Option<Box<RowReading>>,
}

impl TableNavigation {
    // Tell whether a question about the table is on its way.
    pub(super) const fn is_busy(&self) -> bool {
        self.pending.is_some()
            || self.headers.is_some()
            || self.naming.is_some()
            || self.cell_text.is_some()
            || self.row_reading.is_some()
    }
}

struct TableContext {
    table: ObjectAddress,
    cell: Option<ObjectAddress>,
}

struct TableVisit {
    request: RequestTableNavigation,
    table: ObjectAddress,
    intent: TableIntent,
    locating: bool,
    row: Option<i32>,
    cause: u32,
}

#[derive(Clone, Copy)]
enum TableIntent {
    Move(TableStep),
    Headers,
    Fix(FixedKind),
}

impl Navigator {
    // The arrows keep their usual action while the mode is off.
    pub(in super::super) fn execute_table_navigation(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        command: ReaderCommand,
    ) -> Option<Answer> {
        match command {
            ReaderCommand::ToggleTheNavigationOfTables => {
                return Some(self.toggle_table_navigation(desk, focus));
            }
            ReaderCommand::ToggleReadCellORRow => return Some(self.toggle_row_reading(desk)),
            _ => {}
        }
        if let Some(intent) = header_intent(command) {
            return Some(self.visit_table(desk, focus, intent));
        }
        if !self.table.active {
            // The other arrows have another use while the mode is off. This one has none.
            return matches!(command, ReaderCommand::CellOfUp).then(|| {
                let cause = desk.new_cause();
                say_table_notice(desk, TableNavigationNotice::Disabled, cause)
            });
        }
        let direction = match command {
            ReaderCommand::SayAllBackward => TableStep::Left,
            ReaderCommand::SayAllForward => TableStep::Right,
            ReaderCommand::CellOfUp => TableStep::Up,
            ReaderCommand::SayAllFromThePosition => TableStep::Down,
            _ => return None,
        };
        Some(self.visit_table(desk, focus, TableIntent::Move(direction)))
    }

    // Tell whether the arrows with the reader key go through the cells of a table.
    pub(in crate::event_loop) const fn goes_through_table(&self) -> bool {
        self.table.active
    }

    // Activates the table arrows only if a candidate was found.
    fn toggle_table_navigation(&mut self, desk: &mut Desk, focus: Option<ObjectId>) -> Answer {
        let cause = desk.new_cause();
        if self.table.active {
            self.table.active = false;
            return say_table_notice(desk, TableNavigationNotice::Disabled, cause);
        }
        if self.table_context(desk, focus).is_none() {
            return say_table_notice(desk, TableNavigationNotice::Outside, cause);
        }
        self.table.active = true;
        say_table_notice(desk, TableNavigationNotice::Enabled, cause)
    }

    // Starts from the current cell or, if the table is being reviewed, from its first cell.
    fn visit_table(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        intent: TableIntent,
    ) -> Answer {
        let cause = desk.new_cause();
        let Some(context) = self.table_context(desk, focus) else {
            self.table.active = false;
            return say_table_notice(desk, TableNavigationNotice::Outside, cause);
        };
        if context.cell.is_none() && matches!(intent, TableIntent::Fix(_)) {
            return say_table_notice(desk, TableNavigationNotice::Boundary, cause);
        }
        if context.cell.is_none() && matches!(intent, TableIntent::Headers) {
            self.start_header_visit(desk, &context.table, TablePosition::FIRST, cause);
            return Answer::Nothing;
        }
        let (target, query) = match context.cell.as_ref() {
            Some(cell) => (cell.as_reference(), TableNavigationQuery::ReadCellPosition),
            None => (
                context.table.as_reference(),
                TableNavigationQuery::CellAt(TablePosition::FIRST),
            ),
        };
        let mut request = RequestTableNavigation::default();
        if desk
            .live
            .service()
            .start_table_navigation(&mut request, target, query)
            .is_err()
        {
            return say_table_notice(desk, TableNavigationNotice::Unavailable, cause);
        }
        self.table.pending = Some(Box::new(TableVisit {
            request,
            table: context.table,
            intent,
            locating: context.cell.is_some(),
            row: None,
            cause,
        }));
        Answer::Nothing
    }

    // Keeps the browser origin; uses the real focus if there is no point yet.
    fn table_context(&self, desk: &Desk, focus: Option<ObjectId>) -> Option<TableContext> {
        if let Some(context) = self.remembered_table_context(focus) {
            return Some(context);
        }
        let mirror = desk.live.service_ref().mirror();
        let id = self
            .cursor
            .filter(|id| {
                mirror
                    .accessible_object(*id)
                    .is_some_and(|view| safe_view(&view))
            })
            .or_else(|| mirror.id_of(desk.bus.as_str(), desk.path.as_str()))?;
        table_ancestors(mirror, id)
    }

    // Go on with the headers, the name, the text or the row that were asked. A new key leaves the question
    // before, so only one of them can have an answer.
    fn advance_parts(&mut self, desk: &mut Desk, focus: Option<ObjectId>) -> Answer {
        let parts = [
            self.advance_header_visit(desk),
            self.advance_cell_naming(desk, focus),
            self.advance_cell_text(desk),
            self.advance_row_reading(desk),
        ];
        let mut answers = parts.into_iter().filter(|part| *part != Answer::Nothing);
        answers.next().unwrap_or(Answer::Nothing)
    }

    // Advances between the position query and the destination query asynchronously.
    pub(in super::super) fn advance_table_navigation(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
    ) -> Answer {
        let part = self.advance_parts(desk, focus);
        if part != Answer::Nothing {
            return part;
        }
        let Some(mut visit) = self.table.pending.take() else {
            return Answer::Nothing;
        };
        let mut path = TextFixed::<REFERENCE_BYTES>::new();
        let reply = desk.live.service().advance_table_navigation(
            &mut visit.request,
            visit.table.as_reference().sender,
            &mut path,
        );
        match reply {
            Ok(TableNavigationReply::Pending) => {
                self.table.pending = Some(visit);
            }
            Ok(TableNavigationReply::Position(cell)) => {
                return self.use_table_position(desk, visit, cell);
            }
            Ok(TableNavigationReply::CellFound) => {
                return self.present_table_cell(
                    desk,
                    &visit.table,
                    path.as_str(),
                    visit.row,
                    visit.cause,
                );
            }
            Ok(TableNavigationReply::Missing) => {
                return say_table_notice(desk, TableNavigationNotice::Boundary, visit.cause);
            }
            Ok(TableNavigationReply::Unavailable) | Err(_) => {
                // A cell that no longer answers must not hold the next key.
                if visit.locating {
                    self.table.current = None;
                }
                return say_table_notice(desk, TableNavigationNotice::Unavailable, visit.cause);
            }
        }
        Answer::Nothing
    }

    // Requests headers or the neighboring cell of the confirmed position.
    fn use_table_position(
        &mut self,
        desk: &mut Desk,
        visit: Box<TableVisit>,
        cell: domain::TableCellSpan,
    ) -> Answer {
        match visit.intent {
            TableIntent::Headers => {
                self.start_header_visit(desk, &visit.table, cell.origin(), visit.cause);
                Answer::Nothing
            }
            TableIntent::Fix(kind) => {
                self.fix_headers(desk, &visit.table, cell.origin(), kind, visit.cause)
            }
            TableIntent::Move(direction) => {
                let Some(position) = cell.step(direction) else {
                    return say_table_notice(desk, TableNavigationNotice::Boundary, visit.cause);
                };
                let vertical = matches!(direction, TableStep::Up | TableStep::Down);
                let mut visit = visit;
                visit.row = (vertical && self.table.whole_rows).then(|| position.coordinates().0);
                self.request_cell_at(desk, visit, position)
            }
        }
    }

    // Requests the adjacent cell without walking the table tree.
    fn request_cell_at(
        &mut self,
        desk: &mut Desk,
        mut visit: Box<TableVisit>,
        position: TablePosition,
    ) -> Answer {
        visit.locating = false;
        if desk
            .live
            .service()
            .start_table_navigation(
                &mut visit.request,
                visit.table.as_reference(),
                TableNavigationQuery::CellAt(position),
            )
            .is_err()
        {
            return say_table_notice(desk, TableNavigationNotice::Unavailable, visit.cause);
        }
        self.table.pending = Some(visit);
        Answer::Nothing
    }

    // Withdraws the previous request when another key makes the reply obsolete.
    pub(in super::super::super) fn cancel_table_navigation(&mut self, desk: &mut Desk) {
        self.cancel_header_visit(desk);
        self.cancel_cell_naming(desk);
        self.cancel_cell_text(desk);
        self.cancel_row_reading(desk);
        if let Some(mut visit) = self.table.pending.take() {
            desk.live
                .service()
                .cancel_table_navigation(&mut visit.request);
        }
    }

    // Forget the headers that the user fixed, because another application may have the same names later.
    pub(super) fn forget_fixed_headers(&mut self) {
        self.table.fixed = None;
    }

    // Forget the last cell that was told. A shortcut acts on what was said last, and a cell that was read
    // from another place is not the one of the user when they come back.
    pub(in crate::event_loop) fn forget_table_cell(&mut self) {
        self.table.current = None;
    }
}

// Announces the status or limit of the mode in the session language.
fn say_table_notice(desk: &mut Desk, notice: TableNavigationNotice, cause: u32) -> Answer {
    desk.phrase.clear();
    let _ = desk.phrase.write_str(notice.text(desk.language));
    Answer::Phrase(cause)
}

// Header shortcuts that work even with the table arrows off.
fn header_intent(command: ReaderCommand) -> Option<TableIntent> {
    match command {
        ReaderCommand::ReadTableHeaders => Some(TableIntent::Headers),
        ReaderCommand::SetColumnHeadersRow => Some(TableIntent::Fix(FixedKind::ColumnHeaders)),
        ReaderCommand::SetRowHeadersColumn => Some(TableIntent::Fix(FixedKind::RowHeaders)),
        _ => None,
    }
}

// Locates the nearest cell and its table using the current ancestors.
fn table_ancestors(mirror: &Mirror, mut id: ObjectId) -> Option<TableContext> {
    let mut cell = None;
    for _ in 0..HEIGHT_MAXIMUM {
        let view = mirror.accessible_object(id).filter(safe_view)?;
        if supports(view, Interface::Table) {
            return Some(TableContext {
                table: mirror_destination(mirror, id)?,
                cell,
            });
        }
        if cell.is_none() && supports(view, Interface::TableCell) {
            cell = mirror_destination(mirror, id);
        }
        id = view.as_domain().parent_node?;
    }
    None
}

// Uses only the interfaces confirmed by the application.
fn supports(view: ViewObject<'_>, interface: Interface) -> bool {
    !view.obsolete(option_flags::OBSOLETE_INTERFACES) && view.interfaces.has(interface)
}

// Copies the request reference to avoid borrowing the mirror.
fn mirror_destination(mirror: &Mirror, id: ObjectId) -> Option<ObjectAddress> {
    let (sender, path) = mirror.reference(id)?;
    ObjectAddress::from_reference(ReferenceObject { sender, path })
}
