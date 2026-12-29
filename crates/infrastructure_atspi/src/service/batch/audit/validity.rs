use std::time::Instant;

use crate::service::ServiceMirror;
use domain::ReferenceObject;

use super::{RequestReview, Step, TIMEOUT};
use application_layer::queries::StateReview;

impl RequestReview {
    #[must_use]
    pub fn accessible_object(&self) -> ReferenceObject<'_> {
        ReferenceObject {
            sender: &self.accessible_object.sender,
            file_path: &self.accessible_object.file_path,
        }
    }
}

impl ServiceMirror {
    pub fn reset_audit(&mut self, request: &mut RequestReview) {
        let upper_bound = if request.in_progress() {
            request.upper_bound
        } else {
            Instant::now() + TIMEOUT
        };
        self.cancel_review(request);
        request.step = Step::Container;
        request.upper_bound = upper_bound;
        request.current_status = StateReview::InProgress;
        request.pending = None;
        request.clipping = None;
        request.fragments.clear();
        request.start_uncertain = false;
    }
}
