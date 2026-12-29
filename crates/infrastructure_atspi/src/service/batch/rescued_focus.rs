//! Asynchronous confirmation of the real state of a recovered focus.

use application_layer::queries::{FocusConfirmationQueries, QueryRefusal, StateFocusRescued};
use std::time::Duration;

use domain::{ReferenceObject, State, object_current};

use super::individual_query::{EndIndividual, RequestIndividual};
use crate::batch::Query;
use crate::service::ServiceMirror;
use crate::states::set_from_response;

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

impl FocusConfirmationQueries for ServiceMirror {
    type Question = RequestFocusRescued;

    fn start_focus_rescued(
        &mut self,
        request: &mut RequestFocusRescued,
        accessible_object: ReferenceObject<'_>,
    ) -> Result<(), QueryRefusal> {
        self.start_patient_individual(&mut request.0, accessible_object, Query::States)
    }

    fn advance_focus_rescued(
        &mut self,
        request: &mut RequestFocusRescued,
        accessible_object: ReferenceObject<'_>,
    ) -> Result<StateFocusRescued, QueryRefusal> {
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

    fn wait_focus_rescued(&mut self, request: &RequestFocusRescued, patience: Duration) -> bool {
        self.wait_individual(&request.0, patience)
    }

    fn cancel_focus_rescued(&mut self, request: &mut RequestFocusRescued) {
        self.cancel_individual(&mut request.0);
    }
}
