//! Reads the three numbers of a bar without blocking or requesting properties unrelated to the
//! value.

use domain::ProgressPercent;

use crate::batch::{ArgumentsBatch, INTERFACE_PROPERTIES, METHOD_PROPERTIES_GET};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_VALUE, PROPERTY_ORG_A11Y_ATSPI_VALUE_CURRENT_VALUE,
    PROPERTY_ORG_A11Y_ATSPI_VALUE_MAXIMUM_VALUE, PROPERTY_ORG_A11Y_ATSPI_VALUE_MINIMUM_VALUE,
};
use crate::input_event::ReferenceObject;
use crate::service::{ErrorService, ServiceMirror};

use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual};
use super::value_current::fetch_value;

const PROPERTIES: [&str; 3] = [
    PROPERTY_ORG_A11Y_ATSPI_VALUE_CURRENT_VALUE,
    PROPERTY_ORG_A11Y_ATSPI_VALUE_MINIMUM_VALUE,
    PROPERTY_ORG_A11Y_ATSPI_VALUE_MAXIMUM_VALUE,
];

/// The state of a bar's replies.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProgressResponse {
    InProgress,
    Measured(ProgressPercent),
    Unavailable,
}

/// Storage of the three requests in flight.
pub struct RequestProgress {
    fields: [RequestIndividual; PROPERTIES.len()],
    values: [Option<f64>; PROPERTIES.len()],
}

impl Default for RequestProgress {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestProgress {
    /// Reserves the requests when the reader is mounted.
    #[must_use]
    pub fn new() -> Self {
        Self {
            fields: std::array::from_fn(|_| RequestIndividual::new()),
            values: [None; PROPERTIES.len()],
        }
    }
}

impl ServiceMirror {
    /// Requests in parallel the current value and the two ends of its scale.
    ///
    /// # Errors
    /// The bus rejected the request for a property.
    pub fn start_progress(
        &mut self,
        progress: &mut RequestProgress,
        source: ReferenceObject<'_>,
    ) -> Result<(), ErrorService> {
        self.cancel_progress(progress);
        for (request, property) in progress.fields.iter_mut().zip(PROPERTIES) {
            if let Err(error) = self.send_individual(
                request,
                source,
                MethodIndividual {
                    interface: INTERFACE_PROPERTIES,
                    member: METHOD_PROPERTIES_GET,
                    call_arguments: ArgumentsBatch::TwoTexts(
                        INTERFACE_ORG_A11Y_ATSPI_VALUE,
                        property,
                    ),
                },
            ) {
                self.cancel_progress(progress);
                return Err(error);
            }
        }
        Ok(())
    }

    /// Calculates the percentage when the three valid replies have arrived.
    ///
    /// # Errors
    /// The connection loop was closed.
    pub fn advance_progress(
        &mut self,
        progress: &mut RequestProgress,
    ) -> Result<ProgressResponse, ErrorService> {
        for (request, value) in progress.fields.iter_mut().zip(&mut progress.values) {
            if value.is_some() {
                continue;
            }
            match self.advance_individual(request, fetch_value)? {
                EndIndividual::InProgress => {}
                EndIndividual::Response(Some(read)) => *value = Some(read),
                EndIndividual::Response(None) | EndIndividual::Unsuccessful => {
                    self.cancel_progress(progress);
                    return Ok(ProgressResponse::Unavailable);
                }
            }
        }
        let [Some(current), Some(minimum), Some(maximum)] = progress.values else {
            return Ok(ProgressResponse::InProgress);
        };
        Ok(ProgressPercent::from_range(current, minimum, maximum)
            .map_or(ProgressResponse::Unavailable, ProgressResponse::Measured))
    }

    /// Cancels the queries and frees their contexts.
    pub fn cancel_progress(&mut self, progress: &mut RequestProgress) {
        for request in &mut progress.fields {
            self.cancel_individual(request);
        }
        progress.values.fill(None);
    }
}
