//! Moves the review point across the cells of a table.

mod cell_name;
mod cell_text;
mod headers;
mod row;

use std::error::Error;
use std::fmt::Write as _;

use domain::{ObjectAddress, ObjectId, ReaderCommand, TablePosition, TableStep, TextFixed};
use infrastructure_atspi::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_TABLE, INTERFACE_ORG_A11Y_ATSPI_TABLE_CELL,
};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::{Mirror, ViewObject, table::option_flags};
use infrastructure_atspi::navigation_target::HEIGHT_MAXIMUM;
use infrastructure_atspi::service::{
    RequestTableNavigation, TableNavigationQuery, TableNavigationReply,
};
use messages::screen_reader::TableNavigationNotice;

use self::cell_name::{CellNaming, RememberedCell};
use self::headers::{FixedHeaders, FixedKind, HeaderVisit};
use self::row::RowReading;
use super::super::super::ReaderLoop;
use super::{REFERENCE_BYTES, safe_view};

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

impl ReaderLoop {
    // The arrows keep their usual action while the mode is off.
    pub(in super::super) fn execute_table_navigation(
        &mut self,
        command: ReaderCommand,
    ) -> Option<Result<(), Box<dyn Error>>> {
        match command {
            ReaderCommand::ToggleTheNavigationOfTables => {
                return Some(self.toggle_table_navigation());
            }
            ReaderCommand::ToggleReadCellORRow => return Some(self.toggle_row_reading()),
            _ => {}
        }
        if let Some(intent) = header_intent(command) {
            return Some(self.visit_table(intent));
        }
        if !self.commands.navigation.table.active {
            // The other arrows have another use while the mode is off. This one has none.
            return matches!(command, ReaderCommand::CellOfUp).then(|| {
                let cause = self.origin_state.of_source(self.indicator.now_ns());
                self.say_table_notice(TableNavigationNotice::Disabled, cause)
            });
        }
        let direction = match command {
            ReaderCommand::SayAllBackward => TableStep::Left,
            ReaderCommand::SayAllForward => TableStep::Right,
            ReaderCommand::CellOfUp => TableStep::Up,
            ReaderCommand::SayAllFromThePosition => TableStep::Down,
            _ => return None,
        };
        Some(self.visit_table(TableIntent::Move(direction)))
    }

    // Tell whether the arrows with the reader key go through the cells of a table.
    pub(in crate::screen_reader::event_loop) const fn goes_through_table(&self) -> bool {
        self.commands.navigation.table.active
    }

    // Activates the table arrows only if a candidate was found.
    fn toggle_table_navigation(&mut self) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        if self.commands.navigation.table.active {
            self.commands.navigation.table.active = false;
            return self.say_table_notice(TableNavigationNotice::Disabled, cause);
        }
        if self.table_context().is_none() {
            return self.say_table_notice(TableNavigationNotice::Outside, cause);
        }
        self.commands.navigation.table.active = true;
        self.say_table_notice(TableNavigationNotice::Enabled, cause)
    }

    // Starts from the current cell or, if the table is being reviewed, from its first cell.
    fn visit_table(&mut self, intent: TableIntent) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        let Some(context) = self.table_context() else {
            self.commands.navigation.table.active = false;
            return self.say_table_notice(TableNavigationNotice::Outside, cause);
        };
        if context.cell.is_none() && matches!(intent, TableIntent::Fix(_)) {
            return self.say_table_notice(TableNavigationNotice::Boundary, cause);
        }
        if context.cell.is_none() && matches!(intent, TableIntent::Headers) {
            self.start_header_visit(&context.table, TablePosition::FIRST, cause);
            return Ok(());
        }
        let (target, query) = match context.cell.as_ref() {
            Some(cell) => (cell.as_reference(), TableNavigationQuery::ReadCellPosition),
            None => (
                context.table.as_reference(),
                TableNavigationQuery::CellAt(TablePosition::FIRST),
            ),
        };
        let mut request = RequestTableNavigation::new();
        if self
            .live
            .service()
            .start_table_navigation(&mut request, target, query)
            .is_err()
        {
            return self.say_table_notice(TableNavigationNotice::Unavailable, cause);
        }
        self.commands.navigation.table.pending = Some(Box::new(TableVisit {
            request,
            table: context.table,
            intent,
            locating: context.cell.is_some(),
            row: None,
            cause,
        }));
        Ok(())
    }

    // Keeps the browser origin; uses the real focus if there is no point yet.
    fn table_context(&self) -> Option<TableContext> {
        if let Some(context) = self.remembered_table_context() {
            return Some(context);
        }
        let mirror = self.live.service_ref().mirror();
        let id = self
            .commands
            .navigation
            .cursor
            .filter(|id| {
                mirror
                    .accessible_object(*id)
                    .is_some_and(|view| safe_view(&view))
            })
            .or_else(|| mirror.id_of(self.bus.as_str(), self.file_path.as_str()))?;
        table_ancestors(mirror, id)
    }

    // Advances between the position query and the destination query asynchronously.
    pub(in super::super) fn advance_table_navigation(&mut self) -> Result<(), Box<dyn Error>> {
        self.advance_header_visit()?;
        self.advance_cell_naming()?;
        self.advance_cell_text()?;
        self.advance_row_reading()?;
        let Some(mut visit) = self.commands.navigation.table.pending.take() else {
            return Ok(());
        };
        let mut path = TextFixed::<REFERENCE_BYTES>::new();
        let reply = self.live.service().advance_table_navigation(
            &mut visit.request,
            visit.table.as_reference().sender,
            &mut path,
        );
        match reply {
            Ok(TableNavigationReply::Pending) => {
                self.commands.navigation.table.pending = Some(visit);
            }
            Ok(TableNavigationReply::Position(cell)) => {
                return self.use_table_position(visit, cell);
            }
            Ok(TableNavigationReply::CellFound) => {
                return self.present_table_cell(
                    &visit.table,
                    path.as_str(),
                    visit.row,
                    visit.cause,
                );
            }
            Ok(TableNavigationReply::Missing) => {
                return self.say_table_notice(TableNavigationNotice::Boundary, visit.cause);
            }
            Ok(TableNavigationReply::Unavailable) | Err(_) => {
                // A cell that no longer answers must not hold the next key.
                if visit.locating {
                    self.commands.navigation.table.current = None;
                }
                return self.say_table_notice(TableNavigationNotice::Unavailable, visit.cause);
            }
        }
        Ok(())
    }

    // Requests headers or the neighboring cell of the confirmed position.
    fn use_table_position(
        &mut self,
        visit: Box<TableVisit>,
        cell: domain::TableCellSpan,
    ) -> Result<(), Box<dyn Error>> {
        match visit.intent {
            TableIntent::Headers => {
                self.start_header_visit(&visit.table, cell.origin(), visit.cause);
                Ok(())
            }
            TableIntent::Fix(kind) => {
                self.fix_headers(&visit.table, cell.origin(), kind, visit.cause)
            }
            TableIntent::Move(direction) => {
                let Some(position) = cell.step(direction) else {
                    return self.say_table_notice(TableNavigationNotice::Boundary, visit.cause);
                };
                let vertical = matches!(direction, TableStep::Up | TableStep::Down);
                let mut visit = visit;
                visit.row = (vertical && self.commands.navigation.table.whole_rows)
                    .then(|| position.coordinates().0);
                self.request_cell_at(visit, position)
            }
        }
    }

    // Requests the adjacent cell without walking the table tree.
    fn request_cell_at(
        &mut self,
        mut visit: Box<TableVisit>,
        position: TablePosition,
    ) -> Result<(), Box<dyn Error>> {
        visit.locating = false;
        if self
            .live
            .service()
            .start_table_navigation(
                &mut visit.request,
                visit.table.as_reference(),
                TableNavigationQuery::CellAt(position),
            )
            .is_err()
        {
            return self.say_table_notice(TableNavigationNotice::Unavailable, visit.cause);
        }
        self.commands.navigation.table.pending = Some(visit);
        Ok(())
    }

    // Withdraws the previous request when another key makes the reply obsolete.
    pub(in super::super::super) fn cancel_table_navigation(&mut self) {
        self.cancel_header_visit();
        self.cancel_cell_naming();
        self.cancel_cell_text();
        self.cancel_row_reading();
        if let Some(mut visit) = self.commands.navigation.table.pending.take() {
            self.live
                .service()
                .cancel_table_navigation(&mut visit.request);
        }
    }

    // Forget the headers that the user fixed, because another application may have the same names later.
    pub(super) fn forget_fixed_headers(&mut self) {
        self.commands.navigation.table.fixed = None;
    }

    // Forget the last cell that was told. A shortcut acts on what was said last, and a cell that was read
    // from another place is not the one of the user when they come back.
    pub(in crate::screen_reader::event_loop) fn forget_table_cell(&mut self) {
        self.commands.navigation.table.current = None;
    }

    // Announces the status or limit of the mode in the session language.
    fn say_table_notice(
        &mut self,
        notice: TableNavigationNotice,
        cause: u32,
    ) -> Result<(), Box<dyn Error>> {
        self.phrase.clear();
        let _ = self.phrase.write_str(notice.text(self.voice.language()));
        self.say_response_command(cause)
    }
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
        if supports(view, INTERFACE_ORG_A11Y_ATSPI_TABLE) {
            return Some(TableContext {
                table: mirror_destination(mirror, id)?,
                cell,
            });
        }
        if cell.is_none() && supports(view, INTERFACE_ORG_A11Y_ATSPI_TABLE_CELL) {
            cell = mirror_destination(mirror, id);
        }
        id = view.as_domain().parent_node?;
    }
    None
}

// Uses only the interfaces confirmed by the application.
fn supports(view: ViewObject<'_>, interface: &str) -> bool {
    !view.obsolete(option_flags::OBSOLETE_INTERFACES) && view.interfaces.has(interface)
}

// Copies the request reference to avoid borrowing the mirror.
fn mirror_destination(mirror: &Mirror, id: ObjectId) -> Option<ObjectAddress> {
    let (sender, file_path) = mirror.reference(id)?;
    ObjectAddress::from_reference(ReferenceObject { sender, file_path })
}
