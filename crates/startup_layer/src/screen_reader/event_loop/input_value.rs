//! Value changes of the focused control. The signal invalidates the value and the provider replies
//! with the current data. Only one request and one announcement remain per focus.

use std::error::Error;
use std::time::Instant;

use domain::{ObjectId, Role};
use infrastructure_atspi::service::{RequestValueCurrent, StateValueCurrent};
use messages::write_control_value;

use super::ReaderLoop;
use crate::screen_reader::stages::Stage;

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
}

impl ChangeValue {
    pub(super) fn new() -> Self {
        Self {
            request: RequestValueCurrent::new(),
            pending: None,
            declared_value: None,
        }
    }
}

impl ReaderLoop {
    pub(super) fn handle_value_of_the_batch(&mut self, delivered_value: u64) {
        self.discard_value_without_focus();
        let change_event =
            self.verification_batch
                .displayable_with_time()
                .find(|(input_event, _, _)| {
                    input_event.class_kind == "Object"
                        && input_event.value_type == "PropertyChange"
                        && input_event.detail == "accessible-value"
                        && input_event.accessible_object.sender == self.bus.as_str()
                        && input_event.accessible_object.file_path == self.file_path.as_str()
                });
        let Some((input_event, _, hour)) = change_event else {
            return;
        };
        let Some(accessible_object) = self.focus_current() else {
            return;
        };
        let service = self.live.service();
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
        let service = self.live.service();
        self.announcement.input_value.pending = service
            .start_value_current(
                &mut self.announcement.input_value.request,
                input_event.accessible_object,
            )
            .ok()
            .map(|()| ValuePending {
                accessible_object,
                delivered_value,
                hour,
                response: None,
            });
    }

    pub(super) fn advance_value(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(mut pending) = self.announcement.input_value.pending else {
            return Ok(());
        };
        // the field may be a password since its value was asked
        if self.focus_current() != Some(pending.accessible_object) || !self.is_focus_public() {
            self.discard_value();
            return Ok(());
        }
        if pending.response.is_none() {
            let service = self.live.service();
            match service.advance_value_current(&mut self.announcement.input_value.request) {
                Ok(StateValueCurrent::InProgress) => return Ok(()),
                Ok(StateValueCurrent::Amount(input_value)) => pending.response = Some(input_value),
                Ok(StateValueCurrent::Unsuccessful) | Err(_) => {
                    service.cancel_value_current(&mut self.announcement.input_value.request);
                    self.announcement.input_value.pending = None;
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
        self.live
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

    fn say_value(&mut self, pending: ValuePending) -> Result<(), Box<dyn Error>> {
        let Some(input_value) = pending.response else {
            return Ok(());
        };
        if self.announcement.input_value.declared_value
            == Some((pending.accessible_object, input_value))
        {
            return Ok(());
        }
        self.phrase.clear();
        write_control_value(&mut self.phrase, input_value, self.voice.language())?;
        let filtered = self.indicator.now_ns();
        let (cause, _) =
            self.open_announcement(pending.delivered_value, filtered, Some(pending.hour))?;
        self.indicator.stamp(Stage::FocusResolved, cause);
        self.say_first_part(cause)?;
        self.retry.guard();
        self.announcement.input_value.declared_value =
            Some((pending.accessible_object, input_value));
        Ok(())
    }
}
