//! Presents the entry changes that affect the focus and refreshes the data the signal left
//! obsolete.

use std::error::Error;
use std::fmt::{self, Write as _};
use std::time::Instant;

use domain::{ObjectId, Role, TextFixed, object_current};
use infrastructure_atspi::mirror::arena::MAXIMUM_TEXT;
use infrastructure_atspi::mirror::table::option_flags;
use infrastructure_atspi::mirror::{Mirror, ViewObject};
use infrastructure_atspi::service::{BatchFocus, StateBatchFocus};
use infrastructure_speech::ErrorEngineSpeech;
use messages::language::SessionLanguage;
use messages::speak_focus::{write_context_changed, write_focus};

use super::ReaderLoop;
use crate::screen_reader::stages::Stage;

const TOKEN: u16 = option_flags::OBSOLETE_NAME
    | option_flags::OBSOLETE_DESCRIPTION
    | option_flags::OBSOLETE_ROLE
    | option_flags::OBSOLETE_PARENT;

pub(super) struct ChangesToken {
    stated_value: TokenSaid,
    pending: Option<ChangeToken>,
    refresh_cycle: Option<BatchFocus>,
}

#[derive(Clone, Copy)]
struct ChangeToken {
    accessible_object: ObjectId,
    data_fields: u16,
    asked_for_refresh: bool,
}

struct TokenSaid {
    accessible_object: Option<ObjectId>,
    object_name: TextFixed<MAXIMUM_TEXT>,
    details: TextFixed<MAXIMUM_TEXT>,
    role: Role,
    parent_node: Option<ObjectId>,
}

impl TokenSaid {
    fn new_instance() -> Self {
        Self {
            accessible_object: None,
            object_name: TextFixed::new_item(),
            details: TextFixed::new_item(),
            role: Role::Invalid,
            parent_node: None,
        }
    }

    fn remember(&mut self, view: &ViewObject<'_>, data_fields: u16) {
        self.accessible_object = Some(view.id);
        if current_state(view, data_fields, option_flags::OBSOLETE_NAME) {
            self.object_name.clear();
            let _ = self
                .object_name
                .write_str(view.object_name.unwrap_or_default());
        }
        if current_state(view, data_fields, option_flags::OBSOLETE_DESCRIPTION) {
            self.details.clear();
            let _ = self.details.write_str(view.details.unwrap_or_default());
        }
        if current_state(view, data_fields, option_flags::OBSOLETE_ROLE) {
            self.role = view.role;
        }
        if current_state(view, data_fields, option_flags::OBSOLETE_PARENT) {
            self.parent_node = view.parent_node;
        }
    }

    fn author(
        &self,
        change_event: ChangeToken,
        mirror: &Mirror,
        view: &ViewObject<'_>,
        phrase: &mut impl fmt::Write,
        language: SessionLanguage,
    ) -> fmt::Result {
        let data_fields = change_event.data_fields;
        let identity = self.write_identity(view, data_fields, phrase, language)?;
        let details = self.description_new(view, data_fields);
        if let Some(spoken_text) = details {
            if identity {
                phrase.write_str(", ")?;
            }
            phrase.write_str(spoken_text)?;
        }
        if let Some(parent_node) = self.parent_new(mirror, view, data_fields) {
            write_context_changed(
                phrase,
                &parent_node.as_domain(),
                identity || details.is_some(),
                language,
            )?;
        }
        Ok(())
    }

    fn write_identity(
        &self,
        view: &ViewObject<'_>,
        data_fields: u16,
        phrase: &mut impl fmt::Write,
        language: SessionLanguage,
    ) -> Result<bool, fmt::Error> {
        let object_name = view.object_name.filter(|object_name| {
            current_state(view, data_fields, option_flags::OBSOLETE_NAME)
                && *object_name != self.object_name.as_str()
                && !object_name.is_empty()
        });
        let role = if current_state(view, data_fields, option_flags::OBSOLETE_ROLE)
            && view.role != self.role
        {
            view.role
        } else {
            Role::Invalid
        };
        write_focus(phrase, object_name, role, language)?;
        Ok(object_name.is_some() || role != Role::Invalid)
    }

    fn description_new<'a>(&self, view: &ViewObject<'a>, data_fields: u16) -> Option<&'a str> {
        view.details.filter(|details| {
            current_state(view, data_fields, option_flags::OBSOLETE_DESCRIPTION)
                && *details != self.details.as_str()
                && Some(*details) != view.object_name
                && !details.is_empty()
        })
    }

    fn parent_new<'a>(
        &self,
        mirror: &'a Mirror,
        view: &ViewObject<'_>,
        data_fields: u16,
    ) -> Option<ViewObject<'a>> {
        if !current_state(view, data_fields, option_flags::OBSOLETE_PARENT)
            || view.parent_node == self.parent_node
        {
            return None;
        }
        mirror
            .accessible_object(view.parent_node?)
            .filter(|parent_node| object_current(parent_node.states))
    }
}

fn current_state(view: &ViewObject<'_>, data_fields: u16, data_field: u16) -> bool {
    data_fields & data_field != 0 && !view.obsolete(data_field)
}

fn token_requires_refresh(mirror: &Mirror, view: &ViewObject<'_>, data_fields: u16) -> bool {
    let parent_missing = data_fields & option_flags::OBSOLETE_PARENT != 0
        && view.parent_node.is_some_and(|parent_node| {
            mirror
                .accessible_object(parent_node)
                .is_none_or(|parent_node| {
                    parent_node.obsolete(option_flags::OBSOLETE_NAME | option_flags::OBSOLETE_ROLE)
                })
        });
    view.obsolete(data_fields) || parent_missing
}

fn field_of(detail: &str) -> u16 {
    match detail {
        "accessible-name" => option_flags::OBSOLETE_NAME,
        "accessible-description" => option_flags::OBSOLETE_DESCRIPTION,
        "accessible-role" => option_flags::OBSOLETE_ROLE,
        "accessible-parent" => option_flags::OBSOLETE_PARENT,
        _ => 0,
    }
}

impl ChangesToken {
    pub(super) fn new_entries() -> Self {
        Self {
            stated_value: TokenSaid::new_instance(),
            pending: None,
            refresh_cycle: None,
        }
    }

    pub(super) fn without_changes(&self) -> bool {
        self.pending.is_none()
    }
}

impl ReaderLoop {
    pub(super) fn remember_token_of_focus(&mut self) {
        let mirror = self.live.service_ref().mirror();
        let view = mirror
            .id_de(self.bus.as_str(), self.file_path.as_str())
            .and_then(|id| mirror.accessible_object(id));
        let index_card = &mut self.announcement.index_card;
        if index_card.stated_value.accessible_object != view.as_ref().map(|view| view.id) {
            index_card.stated_value = TokenSaid::new_instance();
        }
        if let Some(view) = view {
            index_card.stated_value.remember(&view, TOKEN);
        }
    }

    pub(super) fn handle_changes_token(&mut self) {
        let data_fields = self
            .verification_batch
            .displayable()
            .filter(|(input_event, _)| {
                input_event.class_kind == "Object"
                    && input_event.value_type == "PropertyChange"
                    && input_event.accessible_object.sender == self.bus.as_str()
                    && input_event.accessible_object.file_path == self.file_path.as_str()
            })
            .fold(0, |data_fields, (input_event, _)| {
                data_fields | field_of(input_event.detail)
            });
        if data_fields == 0 {
            return;
        }
        let Some(accessible_object) = self.focus_current() else {
            return;
        };
        let preceding = self
            .announcement
            .index_card
            .pending
            .filter(|pending| pending.accessible_object == accessible_object)
            .map_or(0, |pending| pending.data_fields);
        self.discard_changes_token();
        self.announcement.index_card.pending = Some(ChangeToken {
            accessible_object,
            data_fields: preceding | data_fields,
            asked_for_refresh: false,
        });
    }

    pub(super) fn discard_changes_token(&mut self) {
        self.announcement.index_card.pending = None;
        if let Some(mut batch) = self.announcement.index_card.refresh_cycle.take() {
            self.live.service().cancel_batch_focus(&mut batch);
            if self.batch_free.is_none() {
                self.batch_free = Some(batch);
            }
        }
    }

    pub(super) fn advance_changes_token(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(mut change_event) = self.announcement.index_card.pending else {
            return Ok(());
        };
        if self.focus_current() != Some(change_event.accessible_object) {
            self.discard_changes_token();
            return Ok(());
        }
        if self.batch.is_some() || self.retry.pending().is_some() {
            return Ok(());
        }
        if !self.refresh_of_token_ready(&mut change_event) || self.voice.active() {
            self.announcement.index_card.pending = Some(change_event);
            return Ok(());
        }
        if self.say_changes_token(change_event)? {
            self.announcement.index_card.pending = None;
        } else {
            self.announcement.index_card.pending = Some(change_event);
        }
        Ok(())
    }

    fn refresh_of_token_ready(&mut self, change_event: &mut ChangeToken) -> bool {
        if !change_event.asked_for_refresh {
            change_event.asked_for_refresh = true;
            let mirror = self.live.service_ref().mirror();
            if mirror
                .accessible_object(change_event.accessible_object)
                .is_some_and(|view| token_requires_refresh(mirror, &view, change_event.data_fields))
            {
                let bus = self.bus;
                let file_path = self.file_path;
                self.announcement.index_card.refresh_cycle =
                    self.take_batch(bus.as_str(), file_path.as_str());
            }
        }
        let Some(mut batch) = self.announcement.index_card.refresh_cycle.take() else {
            return true;
        };
        let service = self.live.service();
        if matches!(
            service.advance_batch_focus(&mut batch),
            Ok(StateBatchFocus::InProgress)
        ) {
            self.announcement.index_card.refresh_cycle = Some(batch);
            return false;
        }
        service.cancel_batch_focus(&mut batch);
        if self.batch_free.is_none() {
            self.batch_free = Some(batch);
        }
        true
    }

    fn say_changes_token(&mut self, change_event: ChangeToken) -> Result<bool, Box<dyn Error>> {
        let mirror = self.live.service_ref().mirror();
        let Some(view) = mirror.accessible_object(change_event.accessible_object) else {
            return Ok(true);
        };
        self.phrase.clear();
        let index_card = &mut self.announcement.index_card.stated_value;
        if index_card.accessible_object != Some(view.id) {
            *index_card = TokenSaid::new_instance();
        }
        index_card.author(
            change_event,
            mirror,
            &view,
            &mut self.phrase,
            self.voice.language(),
        )?;
        if !self.phrase.is_empty() && !self.enqueue_change_focus()? {
            return Ok(false);
        }
        if let Some(view) = self
            .live
            .service_ref()
            .mirror()
            .accessible_object(change_event.accessible_object)
        {
            self.announcement
                .index_card
                .stated_value
                .remember(&view, change_event.data_fields);
        }
        Ok(true)
    }

    pub(super) fn enqueue_change_focus(&mut self) -> Result<bool, Box<dyn Error>> {
        let cause = self.origin_state.new_instance();
        self.voice.assign_cause(cause);
        match self.voice.keep_going(self.phrase.as_str()) {
            Ok(()) => {
                self.journal.note(cause, self.phrase.as_str());
                self.indicator.stamp(Stage::OrderTOSpeech, cause);
                self.waiting_pcm = Some(cause);
                self.last_order = Instant::now();
            }
            Err(ErrorEngineSpeech::QueueFull) => return Ok(false),
            Err(ErrorEngineSpeech::TextLong | ErrorEngineSpeech::TextWithNul) => {}
            Err(error) => return Err(error.into()),
        }
        Ok(true)
    }
}
