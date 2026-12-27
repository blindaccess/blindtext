//! Limited presentation of the metadata that changes in the active table.

use std::error::Error;
use std::fmt::Write as _;

use domain::{FieldTable, ObjectId, Role, TextFixed};
use infrastructure_atspi::generated::constants::INTERFACE_ORG_A11Y_ATSPI_TABLE;
use infrastructure_atspi::property_table::field_table;
use infrastructure_atspi::service::{RelatedNameState, RequestNameRelated};
use infrastructure_atspi::variants::{DataVariant, classify};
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
    sayings: [TextTable; FIELDS],
    request: RequestNameRelated,
    querying: Option<FieldTable>,
    response: TextTable,
}

impl ChangesTable {
    pub(super) fn new_entries() -> Self {
        Self {
            origin_state: None,
            pending_items: [None; FIELDS],
            sayings: [TextTable::new_item(); FIELDS],
            request: RequestNameRelated::new_item(),
            querying: None,
            response: TextTable::new_item(),
        }
    }
}

const NULL_PATH: &str = "/org/a11y/atspi/null";

// Tell whether a change says that there is no object any more.
fn is_null_reference(record: &DataVariant<'_>) -> bool {
    matches!(record, DataVariant::Reference(r) if r.file_path.spoken_text() == NULL_PATH)
}

fn contents_value(
    data_field: FieldTable,
    data_record: DataVariant<'_>,
    bus: &str,
) -> Option<ContentTable> {
    let mut spoken_text = TextTable::new_item();
    match data_record {
        DataVariant::TextContent(input_value)
            if data_field.describe() || data_field == FieldTable::Title =>
        {
            let _ = spoken_text.write_str(input_value);
            Some(ContentTable::TextContent(spoken_text))
        }
        DataVariant::Reference(r)
            if !data_field.describe()
                && r.name_bus == bus
                && r.file_path.spoken_text() != NULL_PATH =>
        {
            let _ = spoken_text.write_str(r.file_path.spoken_text());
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
        (view.interfaces.has(INTERFACE_ORG_A11Y_ATSPI_TABLE)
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
            .displayable()
            .filter_map(|(input_event, _)| {
                if input_event.class_kind != "Object" || input_event.value_type != "PropertyChange"
                {
                    return None;
                }
                Some((field_table(input_event.detail)?, input_event))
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
            changes_table.origin_state = Some(origin_state);
            changes_table.pending_items = [None; FIELDS];
            changes_table.sayings = [TextTable::new_item(); FIELDS];
            changes_table.querying = None;
        }
        for (data_field, input_event) in changes {
            if service.mirror().id_de(
                input_event.accessible_object.sender,
                input_event.accessible_object.file_path,
            ) != Some(origin_state)
            {
                continue;
            }
            if changes_table.querying == Some(data_field) {
                service.cancel_name_related(&mut changes_table.request);
                changes_table.querying = None;
            }
            let record = classify(&input_event.input_value).ok();
            // a header that goes away may come back with the same name
            if record.as_ref().is_some_and(is_null_reference) {
                changes_table.sayings[data_field.item_index()] = TextTable::new_item();
            }
            changes_table.pending_items[data_field.item_index()] = record.and_then(|record| {
                contents_value(data_field, record, input_event.accessible_object.sender)
            });
        }
    }

    pub(super) fn discard_changes_table(&mut self) {
        let table = &mut self.announcement.table;
        self.live.service().cancel_name_related(&mut table.request);
        table.origin_state = None;
        table.querying = None;
        table.pending_items = [None; FIELDS];
    }

    pub(super) fn advance_changes_table(&mut self) -> Result<(), Box<dyn Error>> {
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
        if self.batch.is_some() || self.retry.pending().is_some() || self.voice.active() {
            return Ok(());
        }
        let Some((data_field, spoken_text)) = self.resolve_change_table() else {
            return Ok(());
        };
        let item_index = data_field.item_index();
        if !self.say_change_table(data_field, &spoken_text)? {
            return Ok(());
        }
        self.announcement.table.sayings[item_index] = spoken_text;
        self.announcement.table.pending_items[item_index] = None;
        Ok(())
    }

    fn say_change_table(
        &mut self,
        data_field: FieldTable,
        spoken_text: &TextTable,
    ) -> Result<bool, Box<dyn Error>> {
        let previous = &self.announcement.table.sayings[data_field.item_index()];
        if spoken_text.is_empty() || spoken_text.as_str() == previous.as_str() {
            return Ok(true);
        }
        self.phrase.clear();
        write_change_table(
            &mut self.phrase,
            data_field,
            spoken_text.as_str(),
            self.voice.language(),
        )?;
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
            Ok(RelatedNameState::InProgress) => None,
            Ok(RelatedNameState::Completed) => {
                table.querying = None;
                table.pending_items[data_field.item_index()] =
                    Some(ContentTable::TextContent(table.response));
                Some((data_field, table.response))
            }
            Ok(RelatedNameState::Unsuccessful) | Err(_) => {
                service.cancel_name_related(&mut table.request);
                table.querying = None;
                table.pending_items[data_field.item_index()] = None;
                None
            }
        }
    }
}
