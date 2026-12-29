//! Says a cell the mirror does not keep, such as GTK3's transient ones.

use std::error::Error;
use std::fmt::Write as _;

use domain::{ObjectAddress, ObjectId, PresentationData, Role, TextFixed, is_cell_coordinate};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::table::option_flags;
use infrastructure_atspi::service::{RelatedNameState, RequestNameRelated};
use messages::clipboard::text_shortened;
use messages::screen_reader::object_navigation_unavailable;
use messages::{text_data_for_role_in, write_reader_text};

use super::super::safe_view;
use super::{ReaderLoop, TableContext};

pub(super) const NAME_BYTES: usize = 256;

pub(super) struct RememberedCell {
    table: ObjectAddress,
    cell: ObjectAddress,
    anchor: Option<ObjectId>,
    focus: Option<ObjectId>,
}

pub(super) struct CellNaming {
    request: RequestNameRelated,
    table: ObjectAddress,
    cell: ObjectAddress,
    row: Option<i32>,
    cause: u32,
}

impl ReaderLoop {
    // The object that a shortcut acts on: the last cell that was told, or the one of the object navigator. A
    // cell that the mirror does not have gives none, because the navigator is still in another one.
    pub(in super::super) fn activation_point(&self) -> Option<ObjectId> {
        let Some(cell) = self.remembered_table_context().and_then(|table| table.cell) else {
            return self.commands.navigation.cursor;
        };
        let place = cell.as_reference();
        let mirror = self.live.service_ref().mirror();
        mirror.id_of(place.sender, place.file_path)
    }

    // Use the remembered cell while the focus and the object navigator stay in place.
    pub(super) fn remembered_table_context(&self) -> Option<TableContext> {
        let remembered = self.commands.navigation.table.current.as_ref()?;
        let in_place = remembered.anchor == self.commands.navigation.cursor
            && remembered.focus == self.focus_current();
        in_place.then_some(TableContext {
            table: remembered.table,
            cell: Some(remembered.cell),
        })
    }

    // Presents the known cell through the mirror; if it is not listed, requests only its name.
    pub(super) fn present_table_cell(
        &mut self,
        table: &ObjectAddress,
        path: &str,
        row: Option<i32>,
        cause: u32,
    ) -> Result<(), Box<dyn Error>> {
        let bus = table.as_reference().sender;
        let mirror = self.live.service_ref().mirror();
        let known = mirror
            .id_of(bus, path)
            .and_then(|id| mirror.accessible_object(id))
            .is_some_and(|view| {
                safe_view(&view)
                    && !view.obsolete(option_flags::OBSOLETE_NAME)
                    && view
                        .as_domain()
                        .object_name
                        .is_none_or(|name| !is_cell_coordinate(name))
            });
        let cell = ObjectAddress::from_reference(ReferenceObject {
            sender: bus,
            file_path: path,
        });
        let Some(cell) = cell.filter(|_| !known || row.is_some()) else {
            self.commands.navigation.table.current = None;
            return self.load_navigation_token(bus.to_owned(), path.to_owned(), cause);
        };
        let mut request = RequestNameRelated::new();
        if self
            .live
            .service()
            .start_name_related(&mut request, bus, path)
            .is_err()
        {
            return self.say_cell_name(None, cause);
        }
        self.commands.navigation.table.naming = Some(Box::new(CellNaming {
            request,
            table: *table,
            cell,
            row,
            cause,
        }));
        Ok(())
    }

    // Remembers the cell when its name arrives and announces it.
    pub(super) fn advance_cell_naming(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(mut naming) = self.commands.navigation.table.naming.take() else {
            return Ok(());
        };
        let mut name = TextFixed::<NAME_BYTES>::new();
        match self
            .live
            .service()
            .advance_name_related(&mut naming.request, &mut name)
        {
            Ok(RelatedNameState::InProgress) => {
                self.commands.navigation.table.naming = Some(naming);
                Ok(())
            }
            Ok(RelatedNameState::Completed) => {
                self.commands.navigation.table.current = Some(Box::new(RememberedCell {
                    table: naming.table,
                    cell: naming.cell,
                    anchor: self.commands.navigation.cursor,
                    focus: self.focus_current(),
                }));
                if let Some(row) = naming.row {
                    self.start_row_reading(&naming.table, row, naming.cause);
                    return Ok(());
                }
                if self.start_cell_text(&naming.cell, &name, naming.cause) {
                    return Ok(());
                }
                self.say_cell_name(Some(&name), naming.cause)
            }
            _ => self.say_cell_name(None, naming.cause),
        }
    }

    // Withdraws the name request that another shortcut made obsolete.
    pub(super) fn cancel_cell_naming(&mut self) {
        if let Some(mut naming) = self.commands.navigation.table.naming.take() {
            self.live.service().cancel_name_related(&mut naming.request);
        }
    }

    // Says the cell's name and role, or that there is no target. A name that did not fit says so.
    pub(super) fn say_cell_name(
        &mut self,
        name: Option<&TextFixed<NAME_BYTES>>,
        cause: u32,
    ) -> Result<(), Box<dyn Error>> {
        let language = self.voice.language();
        self.phrase.clear();
        match name {
            Some(name) => {
                let mut name = *name;
                name.drop_cut_word();
                if !name.as_str().trim().is_empty() {
                    let _ = write_reader_text(&mut self.phrase, name.as_str().trim(), language);
                    let _ = self.phrase.write_str(", ");
                }
                let role = Role::SpreadsheetCell;
                if let Some(text) =
                    text_data_for_role_in(language, PresentationData::Role(role), role)
                {
                    let _ = write!(self.phrase, "{text}");
                }
                if name.trimmed() {
                    let _ = self.phrase.write_str(text_shortened(language));
                }
            }
            None => {
                let _ = self
                    .phrase
                    .write_str(object_navigation_unavailable(language));
            }
        }
        self.say_response_command(cause)
    }
}
