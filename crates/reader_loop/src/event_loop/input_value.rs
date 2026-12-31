//! Value changes of the focused control. The signal invalidates the value and the provider replies
//! with the current data. Only one request and one announcement remain per focus.

use crate::LoopError;
use std::time::Instant;

use crate::applications::RequestValueCurrent;
use application_layer::{
    marks::Stage,
    pending_phrase::PendingPart,
    queries::{EventBatch, QueryRefusal, Reply, ValueQueries},
};
use domain::{ObjectId, ObjectProperty, ReferenceObject, Role};
use messages::write_control_value;

use super::ReaderLoop;

pub(super) struct ChangeValue {
    request: RequestValueCurrent,
    pending: Option<ValuePending>,
    declared_value: Option<(ObjectId, f64)>,
}

#[derive(Clone, Copy)]
struct ValuePending {
    accessible_object: ObjectId,
    delivered_value: u64,
    hour: Instant,
    response: Option<f64>,
    /// It has to be asked, because there was no room or the answer did not come.
    is_unasked: bool,
    /// The answers that did not come.
    unanswered: u8,
}

/// How many times a value is asked, because no other event may tell it.
const MOST_QUESTIONS: u8 = 3;

impl ChangeValue {
    pub(super) fn new() -> Self {
        Self {
            request: RequestValueCurrent::default(),
            pending: None,
            declared_value: None,
        }
    }
}

impl ReaderLoop {
    pub(super) fn handle_value_of_the_batch(&mut self, delivered_value: u64) {
        self.discard_value_without_focus();
        let focus = ReferenceObject {
            sender: self.desk.bus.as_str(),
            path: self.desk.path.as_str(),
        };
        let change_event = self.events.told().find(|(event, _)| {
            event.property() == Some(ObjectProperty::Value) && event.source == focus
        });
        let Some((_, hour)) = change_event else {
            return;
        };
        let Some(accessible_object) = self.focus_current() else {
            return;
        };
        let service = self.desk.live.service();
        // Checkbox state already describes the numeric value.
        if service
            .mirror()
            .accessible_object(accessible_object)
            .is_none_or(|object| {
                matches!(
                    object.role,
                    Role::BarOfProgress | Role::CheckboxOfVerification
                )
            })
            || !self.is_focus_public()
        {
            return;
        }
        self.ask_value(ValuePending {
            accessible_object,
            delivered_value,
            hour,
            response: None,
            is_unasked: true,
            unanswered: 0,
        });
    }

    // Ask for the value, or leave the question for when there is room.
    fn ask_value(&mut self, pending: ValuePending) {
        let source = ReferenceObject {
            sender: self.desk.bus.as_str(),
            path: self.desk.path.as_str(),
        };
        let input_value = &mut self.announcement.input_value;
        let sent = self
            .desk
            .live
            .service()
            .start_value_current(&mut input_value.request, source);
        let lacks_room = sent.as_ref().is_err_and(QueryRefusal::lacks_room);
        input_value.pending = (sent.is_ok() || lacks_room).then_some(ValuePending {
            is_unasked: lacks_room,
            ..pending
        });
    }

    // Ask again for a value whose answer did not come, some times.
    fn insist_on_value(&mut self, mut pending: ValuePending) {
        let input_value = &mut self.announcement.input_value;
        let service = self.desk.live.service();
        service.cancel_value_current(&mut input_value.request);
        input_value.pending = None;
        pending.unanswered += 1;
        if pending.unanswered < MOST_QUESTIONS {
            self.ask_value(pending);
        }
    }

    pub(super) fn advance_value(&mut self) -> Result<(), LoopError> {
        let Some(mut pending) = self.announcement.input_value.pending else {
            return Ok(());
        };
        // the field may be a password since its value was asked
        if self.focus_current() != Some(pending.accessible_object) || !self.is_focus_public() {
            self.discard_value();
            return Ok(());
        }
        if pending.is_unasked {
            self.ask_value(pending);
            return Ok(());
        }
        if pending.response.is_none() {
            let service = self.desk.live.service();
            match service.advance_value_current(&mut self.announcement.input_value.request) {
                Ok(Reply::Pending) => return Ok(()),
                Ok(Reply::Ready(input_value)) => pending.response = Some(input_value),
                Ok(Reply::Unavailable) | Err(_) => {
                    self.insist_on_value(pending);
                    return Ok(());
                }
            }
        }
        // The value phrase goes after the focus and its continuation.
        if self.details.pending.is_some() || self.voice.active() || self.retry.pending().is_some() {
            self.announcement.input_value.pending = Some(pending);
            return Ok(());
        }
        self.announcement.input_value.pending = None;
        self.say_value(pending)
    }

    pub(super) fn discard_value(&mut self) {
        self.desk
            .live
            .service()
            .cancel_value_current(&mut self.announcement.input_value.request);
        self.announcement.input_value.pending = None;
        self.announcement.input_value.declared_value = None;
    }

    fn discard_value_without_focus(&mut self) {
        let input_value = &self.announcement.input_value;
        let previous = input_value
            .pending
            .map(|pending| pending.accessible_object)
            .or_else(|| {
                input_value
                    .declared_value
                    .map(|(accessible_object, _)| accessible_object)
            });
        if previous.is_some_and(|accessible_object| self.focus_current() != Some(accessible_object))
        {
            self.discard_value();
        }
    }

    fn say_value(&mut self, pending: ValuePending) -> Result<(), LoopError> {
        let Some(input_value) = pending.response else {
            return Ok(());
        };
        if self.announcement.input_value.declared_value
            == Some((pending.accessible_object, input_value))
        {
            return Ok(());
        }
        self.desk.phrase.clear();
        write_control_value(&mut self.desk.phrase, input_value, self.desk.language)?;
        let filtered = self.desk.marker.now_ns();
        let (cause, _) =
            self.open_announcement(pending.delivered_value, filtered, Some(pending.hour))?;
        self.desk.marker.stamp(Stage::FocusResolved, cause);
        self.say_first_part(cause)?;
        self.retry.mark(PendingPart::Content);
        self.announcement.input_value.declared_value =
            Some((pending.accessible_object, input_value));
        Ok(())
    }
}
