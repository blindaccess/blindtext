//! Limited presentation of the metadata that changes in the active table.

use crate::LoopError;
use std::fmt::Write as _;

use crate::applications::RequestNameRelated;
use accessible_mirror::{PATH_NULL, interfaces::Interface};
use application_layer::queries::{EventBatch, NameQueries, Reply};
use domain::{EventValue, FieldTable, Happening, ObjectId, Role, TextFixed, say_if_cut};
use messages::screen_reader::name_cut;
use messages::speak_focus::write_change_table;

use super::{CAPACITY_REFERENCE, ReaderLoop};

type TextTable = TextFixed<CAPACITY_REFERENCE>;
const FIELDS: usize = FieldTable::ALL_MASCULINE.len();

#[derive(Clone, Copy)]
enum ContentTable {
    TextContent(TextTable),
    Reference(TextTable),
}

pub(super) struct ChangesTable {
    origin_state: Option<ObjectId>,
    pending_items: [Option<ContentTable>; FIELDS],
    spoken: [TextTable; FIELDS],
    request: RequestNameRelated,
    querying: Option<FieldTable>,
    response: TextTable,
}

impl ChangesTable {
    // Go to another table, of which nothing was said or asked yet.
    fn follow(&mut self, table: ObjectId) {
        self.origin_state = Some(table);
        self.pending_items = [None; FIELDS];
        self.spoken = [TextTable::new(); FIELDS];
        self.querying = None;
    }

    pub(super) fn new() -> Self {
        Self {
            origin_state: None,
            pending_items: [None; FIELDS],
            spoken: [TextTable::new(); FIELDS],
            request: RequestNameRelated::default(),
            querying: None,
            response: TextTable::new(),
        }
    }
}

fn contents_value(
    data_field: FieldTable,
    value: EventValue<'_>,
    bus: &str,
) -> Option<ContentTable> {
    let mut spoken_text = TextTable::new();
    match value {
        EventValue::Text(text) if data_field.describe() || data_field == FieldTable::Title => {
            let _ = spoken_text.write_str(text.read()?);
            Some(ContentTable::TextContent(spoken_text))
        }
        EventValue::Object(header)
            if !data_field.describe() && header.sender == bus && header.file_path != PATH_NULL =>
        {
            let _ = spoken_text.write_str(header.file_path);
            (!spoken_text.trimmed()).then_some(ContentTable::Reference(spoken_text))
        }
        _ => None,
    }
}

impl ReaderLoop {
    fn table_in_focus(&self) -> Option<ObjectId> {
        let navigation_target = self.focus_current()?;
        let origin_state = self
            .announcement
            .descendant
            .origin_state()
            .unwrap_or(navigation_target);
        let view = self
            .live
            .service_ref()
            .mirror()
            .accessible_object(origin_state)?;
        (view.interfaces.has(Interface::Table)
            || matches!(view.role, Role::Grid | Role::TableInTree))
        .then_some(origin_state)
    }

    pub(super) fn handle_changes_table(&mut self) {
        if self.announcement.table.origin_state.is_some()
            && self.table_in_focus() != self.announcement.table.origin_state
        {
            self.discard_changes_table();
        }
        let mut changes = self
            .verification_batch
            .told()
            .filter_map(|(event, _)| match event.what {
                Happening::Table(field, value) => Some((field, value, event.source)),
                _ => None,
            })
            .peekable();
        if changes.peek().is_none() {
            return;
        }
        let Some(origin_state) = self.table_in_focus() else {
            return;
        };
        let service = self.live.service();
        let changes_table = &mut self.announcement.table;
        if changes_table.origin_state != Some(origin_state) {
            service.cancel_name_related(&mut changes_table.request);
            changes_table.follow(origin_state);
        }
        for (data_field, value, object) in changes {
            if service.mirror().id_of(object.sender, object.file_path) != Some(origin_state) {
                continue;
            }
            if changes_table.querying == Some(data_field) {
                service.cancel_name_related(&mut changes_table.request);
                changes_table.querying = None;
            }
            // a header that goes away may come back with the same name
            if matches!(value, EventValue::Object(header) if header.file_path == PATH_NULL) {
                changes_table.spoken[data_field.item_index()] = TextTable::new();
            }
            changes_table.pending_items[data_field.item_index()] =
                contents_value(data_field, value, object.sender);
        }
    }

    pub(super) fn discard_changes_table(&mut self) {
        let table = &mut self.announcement.table;
        self.live.service().cancel_name_related(&mut table.request);
        table.origin_state = None;
        table.querying = None;
        table.pending_items = [None; FIELDS];
    }

    pub(super) fn advance_changes_table(&mut self) -> Result<(), LoopError> {
        let Some(origin_state) = self.announcement.table.origin_state else {
            return Ok(());
        };
        if self
            .announcement
            .table
            .pending_items
            .iter()
            .all(Option::is_none)
        {
            return Ok(());
        }
        if self.table_in_focus() != Some(origin_state) {
            self.discard_changes_table();
            return Ok(());
        }
        if self.details.pending.is_some() || self.retry.pending().is_some() || self.voice.active() {
            return Ok(());
        }
        let Some((data_field, spoken_text)) = self.resolve_change_table() else {
            return Ok(());
        };
        let item_index = data_field.item_index();
        if !self.say_change_table(data_field, &spoken_text)? {
            return Ok(());
        }
        self.announcement.table.spoken[item_index] = spoken_text;
        self.announcement.table.pending_items[item_index] = None;
        Ok(())
    }

    fn say_change_table(
        &mut self,
        data_field: FieldTable,
        spoken_text: &TextTable,
    ) -> Result<bool, LoopError> {
        let previous = &self.announcement.table.spoken[data_field.item_index()];
        // two texts that did not fit may differ in the end that is missing
        let is_same = !spoken_text.trimmed() && spoken_text.as_str() == previous.as_str();
        if spoken_text.is_empty() || is_same {
            return Ok(true);
        }
        let mut shown = *spoken_text;
        say_if_cut(&mut shown, name_cut(self.language));
        self.phrase.clear();
        write_change_table(&mut self.phrase, data_field, shown.as_str(), self.language)?;
        self.enqueue_change_focus()
    }

    fn resolve_change_table(&mut self) -> Option<(FieldTable, TextTable)> {
        let table = &mut self.announcement.table;
        let data_field = table.querying.or_else(|| {
            FieldTable::ALL_MASCULINE
                .into_iter()
                .find(|data_field| table.pending_items[data_field.item_index()].is_some())
        })?;
        let file_path = match table.pending_items[data_field.item_index()]? {
            ContentTable::Reference(file_path) => file_path,
            ContentTable::TextContent(spoken_text) => return Some((data_field, spoken_text)),
        };
        let service = self.live.service();
        if table.querying.is_none() {
            table.response.clear();
            if service
                .start_name_related(&mut table.request, self.bus.as_str(), file_path.as_str())
                .is_err()
            {
                table.pending_items[data_field.item_index()] = None;
                return None;
            }
            table.querying = Some(data_field);
        }
        match service.advance_name_related(&mut table.request, &mut table.response) {
            Ok(Reply::Pending) => None,
            Ok(Reply::Ready(())) => {
                // the reference stays until the name is said: the header may be a password by then
                table.querying = None;
                Some((data_field, table.response))
            }
            Ok(Reply::Unavailable) | Err(_) => {
                service.cancel_name_related(&mut table.request);
                table.querying = None;
                table.pending_items[data_field.item_index()] = None;
                None
            }
        }
    }
}
