//! Limited presentation of the metadata that changes in the active table.

use crate::LoopError;

use crate::applications::RequestNameRelated;
use accessible_mirror::interfaces::Interface;
use application_layer::{
    queries::{EventBatch, NameQueries, Reply},
    table_changes::{TableChanges, TableContent, TableText},
};
use domain::{FieldTable, Happening, ObjectId, Role, say_if_cut};
use messages::screen_reader::name_cut;
use messages::speak_focus::write_change_table;

use super::ReaderLoop;

/// The changes of the table that has the focus, and the question for the name of a header.
#[derive(Default)]
pub(super) struct ChangesTable {
    changes: TableChanges,
    request: RequestNameRelated,
    querying: Option<FieldTable>,
    response: TableText,
    /// The answers about the header that did not come.
    unanswered: u8,
}

/// How many times the name of a header is asked, because no other event brings it.
const MOST_QUESTIONS: u8 = 3;

impl ReaderLoop {
    fn table_in_focus(&self) -> Option<ObjectId> {
        let navigation_target = self.focus_current()?;
        let origin_state = self
            .announcement
            .descendant
            .origin_state()
            .unwrap_or(navigation_target);
        let view = self
            .desk
            .live
            .service_ref()
            .mirror()
            .accessible_object(origin_state)?;
        (view.interfaces.has(Interface::Table)
            || matches!(view.role, Role::Grid | Role::TableInTree))
        .then_some(origin_state)
    }

    pub(super) fn handle_changes_table(&mut self) {
        let followed = self.announcement.table.changes.table();
        if followed.is_some() && self.table_in_focus() != followed {
            self.discard_changes_table();
        }
        let mut changes = self
            .events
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
        let service = self.desk.live.service();
        let changes_table = &mut self.announcement.table;
        if changes_table.changes.table() != Some(origin_state) {
            service.cancel_name_related(&mut changes_table.request);
            changes_table.querying = None;
            changes_table.changes.follow(origin_state);
        }
        for (data_field, value, object) in changes {
            if service.mirror().id_of(object.sender, object.path) != Some(origin_state) {
                continue;
            }
            if changes_table.querying == Some(data_field) {
                service.cancel_name_related(&mut changes_table.request);
                changes_table.querying = None;
            }
            changes_table.unanswered = 0;
            changes_table.changes.note(data_field, value, object.sender);
        }
    }

    pub(super) fn discard_changes_table(&mut self) {
        let table = &mut self.announcement.table;
        self.desk
            .live
            .service()
            .cancel_name_related(&mut table.request);
        table.querying = None;
        table.changes.leave();
    }

    pub(super) fn advance_changes_table(&mut self) -> Result<(), LoopError> {
        let changes = &self.announcement.table.changes;
        let Some(origin_state) = changes.table().filter(|_| changes.next().is_some()) else {
            return Ok(());
        };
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
        if self.say_change_table(data_field, &spoken_text)? {
            let changes = &mut self.announcement.table.changes;
            changes.finish(data_field, spoken_text);
        }
        Ok(())
    }

    // Say the new text of a field, if it has one. Tells whether nothing is left to say of it.
    fn say_change_table(
        &mut self,
        data_field: FieldTable,
        spoken_text: &TableText,
    ) -> Result<bool, LoopError> {
        let changes = &self.announcement.table.changes;
        if !changes.is_news(data_field, spoken_text) {
            return Ok(true);
        }
        let mut shown = *spoken_text;
        say_if_cut(&mut shown, name_cut(self.desk.language));
        self.desk.phrase.clear();
        write_change_table(
            &mut self.desk.phrase,
            data_field,
            shown.as_str(),
            self.desk.language,
        )?;
        self.enqueue_change_focus()
    }

    fn resolve_change_table(&mut self) -> Option<(FieldTable, TableText)> {
        let table = &mut self.announcement.table;
        // the answer that is on its way goes before a field that changed later
        let next = || table.changes.next().map(|(field, _)| field);
        let data_field = table.querying.or_else(next)?;
        let content = table.changes.content(data_field)?;
        let file_path = match content {
            TableContent::Header(file_path) => file_path,
            TableContent::Text(spoken_text) => return Some((data_field, spoken_text)),
        };
        let service = self.desk.live.service();
        if table.querying.is_none() {
            table.response.clear();
            let sent = service.start_name_related(
                &mut table.request,
                self.desk.bus.as_str(),
                file_path.as_str(),
            );
            if let Err(refusal) = sent {
                // without room it is asked again in the next round
                if !refusal.lacks_room() {
                    table.changes.drop_field(data_field);
                }
                return None;
            }
            table.querying = Some(data_field);
        }
        match service.advance_name_related(&mut table.request, &mut table.response) {
            Ok(Reply::Pending) => None,
            Ok(Reply::Ready(())) => {
                // the reference stays until the name is said: the header may be a password by then
                table.querying = None;
                table.unanswered = 0;
                Some((data_field, table.response))
            }
            outcome => {
                service.cancel_name_related(&mut table.request);
                table.querying = None;
                let lacks_room = outcome.is_err_and(|refusal| refusal.lacks_room());
                table.unanswered += u8::from(!lacks_room);
                if table.unanswered >= MOST_QUESTIONS {
                    table.unanswered = 0;
                    table.changes.drop_field(data_field);
                }
                None
            }
        }
    }
}
