//! Says a cell the mirror does not keep, such as GTK3's transient ones.

use crate::LoopError;
use std::fmt::Write as _;

use crate::applications::RequestNameRelated;
use accessible_mirror::{Mirror, option_flags};
use application_layer::queries::{NameQueries, Reply};
use domain::{
    ObjectAddress, ObjectId, PresentationData, ReferenceObject, Role, TextFixed, hides_cell_content,
};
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

// Tell whether the mirror has a name for the cell that says what is written in it.
fn has_content(mirror: &Mirror, bus: &str, path: &str) -> bool {
    let cell = mirror
        .id_of(bus, path)
        .and_then(|id| mirror.accessible_object(id));
    cell.is_some_and(|view| {
        let name = view.as_domain().object_name.unwrap_or_default();
        safe_view(&view) && !view.obsolete(option_flags::OBSOLETE_NAME) && !hides_cell_content(name)
    })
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
    ) -> Result<(), LoopError> {
        let bus = table.as_reference().sender;
        let mirror = self.live.service_ref().mirror();
        let known = has_content(mirror, bus, path);
        let cell = ObjectAddress::from_reference(ReferenceObject {
            sender: bus,
            file_path: path,
        });
        let Some(cell) = cell.filter(|_| !known || row.is_some()) else {
            self.commands.navigation.table.current = None;
            return self.load_navigation_token(bus.to_owned(), path.to_owned(), cause);
        };
        let mut request = RequestNameRelated::default();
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
    pub(super) fn advance_cell_naming(&mut self) -> Result<(), LoopError> {
        let Some(mut naming) = self.commands.navigation.table.naming.take() else {
            return Ok(());
        };
        let mut name = TextFixed::<NAME_BYTES>::new();
        match self
            .live
            .service()
            .advance_name_related(&mut naming.request, &mut name)
        {
            Ok(Reply::Pending) => {
                self.commands.navigation.table.naming = Some(naming);
                Ok(())
            }
            Ok(Reply::Ready(())) => {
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
    ) -> Result<(), LoopError> {
        let language = self.language;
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use accessible_mirror::{LimitsMirror, Mirror, interfaces::Interfaces};
    use domain::{Role, State, StateSet};

    use super::has_content;

    // A cell without a name keeps its text in a paragraph, and so its name is not enough.
    #[test]
    fn only_a_name_with_content_is_enough() {
        let mut mirror = Mirror::new(LimitsMirror {
            applications: 1,
            objects_per_application: 8,
            bytes_arena: 4096,
        })
        .unwrap();
        mirror.register_application(":1.7").unwrap();
        let mut states = StateSet::default();
        states.insert_item(State::VisibleInScreen);
        for (name, is_enough) in [("", false), ("  ", false), ("A1", false), ("Total", true)] {
            let mut cell = mirror.edit(":1.7", "/cell").unwrap();
            cell.index_card(name, "", 0, Some((":1.7", "/table")));
            cell.role(Role::SpreadsheetCell.input_value());
            cell.states(states);
            cell.interfaces(Interfaces::default());
            assert_eq!(has_content(&mirror, ":1.7", "/cell"), is_enough, "{name:?}");
        }
        assert!(!has_content(&mirror, ":1.7", "/new"));
    }
}
