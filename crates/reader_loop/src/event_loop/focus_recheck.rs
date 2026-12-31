//! Ask again for a focused object left unknown by lost events or a busy application.

use crate::LoopError;
use std::time::Instant;

use crate::applications::BatchFocus;
use accessible_mirror::{ViewObject, option_flags};
use application_layer::known_objects::web_metadata::append as append_metadata;
use application_layer::{
    focus_questions::{FocusQuestions, FocusReply, QuestionTurn},
    known_objects::text_field::current_object,
    queries::{CardQueries, EventBatch, StateBatchFocus},
    waiting_speech::Scope,
};
use domain::{ClassAnnouncement, Role};
use messages::command_notice::CommandNotice;

use super::ReaderLoop;
use super::source_items::NoticeText;

/// The question for the object that already has the focus, and what decides when to ask it.
pub(super) struct FocusRecheck {
    request: Box<BatchFocus>,
    questions: FocusQuestions,
}

impl FocusRecheck {
    // Start without a query.
    pub(super) fn new() -> Self {
        Self {
            request: Box::new(BatchFocus::default()),
            questions: FocusQuestions::default(),
        }
    }
}

impl ReaderLoop {
    // Schedule the query when the lost events may include those of the focus.
    pub(super) fn note_lost_events(&mut self) {
        if !self.desk.bus.trimmed() && self.events.lost_events_of(self.desk.bus.as_str()) {
            self.cancel_focus_question();
            let recheck = &mut self.announcement.rescue_focus.recheck;
            recheck.questions.note_loss(Instant::now());
            // The return to a window may be among the lost events.
            if self.announcement.last_focus.take_left_window() {
                self.forget_announcement();
            }
        }
    }

    // Insist on a focus whose application did not answer in time.
    pub(super) fn note_unanswered_focus(&mut self, announced: bool) {
        let lacks_attributes = announced
            && self
                .focused_view()
                .is_some_and(|view| view.obsolete(option_flags::OBSOLETE_ATTRIBUTES));
        let last_key = self.desk.causes.last_key().map(|key| key.cause);
        let questions = &mut self.announcement.rescue_focus.recheck.questions;
        if lacks_attributes {
            questions.note_missing_attributes(last_key);
        }
        questions.insist(announced, Instant::now());
    }

    // Tell whether the object that has the focus is not even in the mirror.
    pub(super) fn focus_has_no_card(&self) -> bool {
        self.focused_view().is_none()
    }

    // Tell whether nothing can be said of the object that has the focus.
    pub(super) fn focus_is_unknown(&self) -> bool {
        self.focused_view().is_none_or(|view| is_blank(&view))
    }

    // The object that has the focus, if the mirror knows it.
    fn focused_view(&self) -> Option<ViewObject<'_>> {
        let mirror = self.desk.live.service_ref().mirror();
        mirror.accessible_object(mirror.id_of(self.desk.bus.as_str(), self.desk.path.as_str())?)
    }

    // Complete the focus in the mirror and announce it if it is still unspoken.
    pub(super) fn advance_focus_recheck(&mut self) -> Result<(), LoopError> {
        if !self.query_focus_again() {
            return Ok(());
        }
        let recheck = &self.announcement.rescue_focus.recheck;
        if !recheck.questions.is_unannounced() {
            return self.say_late_attributes();
        }
        let service = self.desk.live.service_ref();
        let object = current_object(
            service.mirror(),
            self.desk.bus.as_str(),
            self.desk.path.as_str(),
        );
        if object.is_none() || self.focus_is_unknown() {
            return self.explain_unknown_focus();
        }
        self.announcement.rescue_focus.recheck.questions.note_told();
        let time = self.desk.marker.now_ns();
        self.speak(time, time, None)
    }

    // Add what a page tells of the focus, which came after the rest of it was said.
    fn say_late_attributes(&mut self) -> Result<(), LoopError> {
        let view = self.focused_view();
        let object = view.filter(|view| !view.obsolete(option_flags::OBSOLETE_ATTRIBUTES));
        let object = object.map(|view| view.id);
        let last_key = self.desk.causes.last_key().map(|key| key.cause);
        let questions = &mut self.announcement.rescue_focus.recheck.questions;
        let Some(object) = object.filter(|_| questions.take_late_attributes(last_key)) else {
            return Ok(());
        };
        let mut text = NoticeText::new();
        let mirror = self.desk.live.service_ref().mirror();
        append_metadata(&mut text, mirror, object, self.desk.language);
        if text.is_empty() {
            return Ok(());
        }
        let scope = Scope::Object(object);
        self.speak_in(scope, text.as_str(), ClassAnnouncement::AnnouncementPolite)
            .map(|_| ())
    }

    // Say that the focus cannot be read, once nobody insists any more. An application that has gone
    // leaves no focus.
    fn explain_unknown_focus(&mut self) -> Result<(), LoopError> {
        if self.focus_is_being_asked() || !self.focus_is_unknown() {
            return Ok(());
        }
        self.announcement.rescue_focus.recheck.questions.note_told();
        let mirror = self.desk.live.service_ref().mirror();
        if mirror.application_layer(self.desk.bus.as_str()).is_none() {
            return Ok(());
        }
        let notice = CommandNotice::UnknownFocus.text(self.desk.language);
        self.queue_notice(Scope::UnknownFocus, notice)
    }

    // Move the query forward and tell whether one has just ended.
    fn query_focus_again(&mut self) -> bool {
        let recheck = &mut self.announcement.rescue_focus.recheck;
        let service = self.desk.live.service();
        let reply = match recheck.questions.turn(Instant::now()) {
            QuestionTurn::Nothing => return false,
            QuestionTurn::Send => {
                let (bus, path) = (self.desk.bus.as_str(), self.desk.path.as_str());
                service.send_patient_focus(&mut recheck.request, bus, path)
            }
            QuestionTurn::Collect => service.advance_batch_focus(&mut recheck.request),
        };
        let reply = match reply {
            Ok(StateBatchFocus::InProgress) => FocusReply::InProgress,
            Ok(StateBatchFocus::Completed(outcome)) if outcome.deadline_elapsed => {
                FocusReply::TimedOut
            }
            Ok(StateBatchFocus::Completed(_)) | Err(_) => FocusReply::Ended,
        };
        let is_unknown = self.focus_is_unknown();
        let questions = &mut self.announcement.rescue_focus.recheck.questions;
        questions.follow(reply, is_unknown, Instant::now())
    }

    // Tell whether the data of the focus is still on its way.
    pub(super) fn focus_is_being_asked(&self) -> bool {
        self.announcement.rescue_focus.recheck.questions.is_asked()
    }

    // Tell whether the focus is the same and only waits for the data that a loss took away.
    pub(super) fn focus_is_being_confirmed(&self) -> bool {
        self.announcement
            .rescue_focus
            .recheck
            .questions
            .is_confirming()
    }

    // Drop the query when another object takes the focus.
    pub(super) fn discard_focus_recheck(&mut self) {
        self.cancel_focus_question();
        self.announcement.rescue_focus.recheck.questions = FocusQuestions::default();
    }

    // Cancel the question that is in flight, if there is one.
    fn cancel_focus_question(&mut self) {
        let recheck = &mut self.announcement.rescue_focus.recheck;
        if recheck.questions.turn(Instant::now()) == QuestionTurn::Collect {
            self.desk
                .live
                .service()
                .cancel_batch_focus(&mut recheck.request);
        }
    }
}

// Tell whether an object came without what it is and what it is called.
fn is_blank(view: &ViewObject<'_>) -> bool {
    let is_empty = |text: Option<&str>| text.is_none_or(|text| text.trim().is_empty());
    view.role == Role::Invalid && is_empty(view.object_name) && is_empty(view.details)
}

#[cfg(test)]
mod tests {
    use super::*;
    use accessible_mirror::test_objects::mirror_with;

    // A complete answer without a role or a name says as little as no answer.
    #[test]
    fn an_object_without_role_or_name_is_blank() {
        for (name, role, expected) in [
            ("", Role::Invalid, true),
            ("Accept", Role::Invalid, false),
            ("", Role::ControlButton, false),
        ] {
            let mirror = mirror_with(":1.7", "/object", name, role);
            let view = mirror
                .accessible_object(mirror.id_of(":1.7", "/object").unwrap())
                .unwrap();
            assert_eq!(is_blank(&view), expected, "{name} {role:?}");
        }
    }
}
