//! Presents the entry changes that affect the focus and refreshes the data the signal left
//! obsolete.

use crate::LoopError;
use std::time::Instant;

use crate::applications::BatchFocus;
use application_layer::{
    SpeechRefusal,
    focus_card::{CardChange, SaidCard, WHOLE_CARD, field_of, needs_answer},
    marks::Stage,
    queries::{CardQueries, EventBatch, StateBatchFocus},
};
use domain::ReferenceObject;

use super::ReaderLoop;

/// What was said of the focus, and the change that waits for its data or for the voice.
pub(super) struct CardChanges {
    said: SaidCard,
    pending: Option<CardChange>,
    refresh_cycle: Option<BatchFocus>,
}

impl CardChanges {
    pub(super) fn new() -> Self {
        Self {
            said: SaidCard::default(),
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
            .id_of(self.bus.as_str(), self.path.as_str())
            .and_then(|id| mirror.accessible_object(id));
        let index_card = &mut self.announcement.index_card;
        if !index_card.said.is_of(view.as_ref().map(|view| view.id)) {
            index_card.said = SaidCard::default();
        }
        if let Some(view) = view {
            index_card.said.remember(&view, WHOLE_CARD);
        }
    }

    pub(super) fn handle_changes_token(&mut self) {
        let focus = ReferenceObject {
            sender: self.bus.as_str(),
            path: self.path.as_str(),
        };
        let data_fields = self
            .events
            .told()
            .filter(|(event, _)| event.source == focus)
            .filter_map(|(event, _)| event.property())
            .fold(0, |fields, property| fields | field_of(property));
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
            .filter(|pending| pending.object == accessible_object)
            .map_or(0, |pending| pending.fields);
        self.discard_changes_token();
        self.announcement.index_card.pending = Some(CardChange {
            object: accessible_object,
            fields: preceding | data_fields,
            was_asked: false,
        });
    }

    pub(super) fn discard_changes_token(&mut self) {
        self.announcement.index_card.pending = None;
        if let Some(mut batch) = self.announcement.index_card.refresh_cycle.take() {
            self.live.service().cancel_batch_focus(&mut batch);
            if self.details.free.is_none() {
                self.details.free = Some(batch);
            }
        }
    }

    pub(super) fn advance_changes_token(&mut self) -> Result<(), LoopError> {
        let Some(mut change_event) = self.announcement.index_card.pending else {
            return Ok(());
        };
        if self.focus_current() != Some(change_event.object) {
            self.discard_changes_token();
            return Ok(());
        }
        if self.details.pending.is_some() || self.retry.pending().is_some() {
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

    fn refresh_of_token_ready(&mut self, change_event: &mut CardChange) -> bool {
        if !change_event.was_asked {
            change_event.was_asked = true;
            let mirror = self.live.service_ref().mirror();
            if mirror
                .accessible_object(change_event.object)
                .is_some_and(|view| needs_answer(mirror, &view, change_event.fields))
            {
                let bus = self.bus;
                let file_path = self.path;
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
        if self.details.free.is_none() {
            self.details.free = Some(batch);
        }
        true
    }

    fn say_changes_token(&mut self, change_event: CardChange) -> Result<bool, LoopError> {
        let mirror = self.live.service_ref().mirror();
        let Some(view) = mirror.accessible_object(change_event.object) else {
            return Ok(true);
        };
        self.phrase.clear();
        let said = &mut self.announcement.index_card.said;
        if !said.is_of(Some(view.id)) {
            *said = SaidCard::default();
        }
        said.write_news(change_event, mirror, &view, &mut self.phrase, self.language)?;
        if !self.phrase.is_empty() && !self.enqueue_change_focus()? {
            return Ok(false);
        }
        if let Some(view) = self
            .live
            .service_ref()
            .mirror()
            .accessible_object(change_event.object)
        {
            self.announcement
                .index_card
                .said
                .remember(&view, change_event.fields);
        }
        Ok(true)
    }

    pub(super) fn enqueue_change_focus(&mut self) -> Result<bool, LoopError> {
        let cause = self.causes.new_cause();
        self.voice.assign_cause(cause);
        match self.voice.keep_going(self.phrase.as_str()) {
            Ok(()) => {
                self.journal.note(cause, self.phrase.as_str());
                self.marker.stamp(Stage::OrderTOSpeech, cause);
                self.awaited.await_first(cause);
                self.awaited.note_order(Instant::now());
            }
            Err(SpeechRefusal::NoRoom) => return Ok(false),
            Err(SpeechRefusal::Unsayable) => {}
            Err(error) => return Err(error.into()),
        }
        Ok(true)
    }
}
