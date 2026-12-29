//! Asynchronous confirmation of the real state of a recovered focus.

use std::time::Duration;

use domain::{State, object_current};

use super::individual_query::{EndIndividual, RequestIndividual};
use crate::batch::Query;
use crate::input_event::ReferenceObject;
use crate::service::{ErrorService, ServiceMirror};
use crate::states::set_from_response;

/// Result of the recovered-focus confirmation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateFocusRescued {
    InProgress,
    ConfirmedItem,
    /// The object says that it does not have the focus.
    Discarded,
    /// Nobody knows, because the application gave no answer.
    Unanswered,
}

/// Reusable storage to confirm a recovered focus.
pub struct RequestFocusRescued(RequestIndividual);

impl Default for RequestFocusRescued {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestFocusRescued {
    /// Creates an empty request.
    #[must_use]
    pub fn new() -> Self {
        Self(RequestIndividual::new())
    }
}

impl ServiceMirror {
    /// Starts the state query without waiting.
    ///
    /// # Errors
    /// The application is not registered or the request could not be sent.
    pub fn start_focus_rescued(
        &mut self,
        request: &mut RequestFocusRescued,
        accessible_object: ReferenceObject<'_>,
    ) -> Result<(), ErrorService> {
        self.start_patient_individual(&mut request.0, accessible_object, Query::States)
    }

    /// Collects the reply and stores the states if they are valid.
    ///
    /// `accessible_object` must be the same one the request was started with.
    ///
    /// # Errors
    /// The connection closed or the object could not be stored in the mirror.
    pub fn advance_focus_rescued(
        &mut self,
        request: &mut RequestFocusRescued,
        accessible_object: ReferenceObject<'_>,
    ) -> Result<StateFocusRescued, ErrorService> {
        let states = match self.advance_individual(&mut request.0, set_from_response)? {
            EndIndividual::InProgress => return Ok(StateFocusRescued::InProgress),
            EndIndividual::Response(Some(states)) => states,
            EndIndividual::Response(None) | EndIndividual::Unsuccessful => {
                return Ok(StateFocusRescued::Unanswered);
            }
        };
        let states = self
            .mirror
            .edit(accessible_object.sender, accessible_object.file_path)?
            .of_question(request.0.question)
            .states(states);
        let (bus, path) = (accessible_object.sender, accessible_object.file_path);
        if self.mirror.doubts_states(bus, path) {
            // some events were lost after the question, so its answer decides nothing
            return Ok(StateFocusRescued::Unanswered);
        }
        Ok(
            if states.includes(State::Focused) && object_current(states) {
                StateFocusRescued::ConfirmedItem
            } else {
                StateFocusRescued::Discarded
            },
        )
    }

    /// Wait for a reply during startup, but no longer than this.
    #[must_use]
    pub fn wait_focus_rescued(
        &mut self,
        request: &RequestFocusRescued,
        patience: Duration,
    ) -> bool {
        self.wait_individual(&request.0, patience)
    }

    /// Cancels the request and discards its later replies.
    pub fn cancel_focus_rescued(&mut self, request: &mut RequestFocusRescued) {
        self.cancel_individual(&mut request.0);
    }
}
