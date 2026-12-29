//! Reads the label that has a known place in a window, when the mirror may not have it yet.

use application_layer::queries::{LabelQueries, QueryRefusal, Reply};
use std::fmt::Write as _;

use domain::{ReferenceObject, Role, TextFixed};

use crate::batch::Query;
use crate::service::ServiceMirror;

use super::CAPACITY_REFERENCE;
use super::hyperlink::copy_path;
use super::individual_query::{EndIndividual, RequestIndividual, role_of};
use super::object_child::child_method;
use super::related_name::copy_name;

#[derive(Clone, Copy)]
enum Step {
    Child,
    Role,
    Name,
}

/// The label that is asked for, and the answer that is on its way.
pub struct RequestLabelAt {
    request: RequestIndividual,
    bus: TextFixed<CAPACITY_REFERENCE>,
    path: TextFixed<CAPACITY_REFERENCE>,
    step: Step,
}

impl Default for RequestLabelAt {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestLabelAt {
    /// Reserves the storage of one question.
    #[must_use]
    pub fn new() -> Self {
        Self {
            request: RequestIndividual::new(),
            bus: TextFixed::new(),
            path: TextFixed::new(),
            step: Step::Child,
        }
    }
}

impl LabelQueries for ServiceMirror {
    type Question = RequestLabelAt;

    fn start_label_at(
        &mut self,
        label: &mut RequestLabelAt,
        window: ReferenceObject<'_>,
        place: i32,
    ) -> Result<(), QueryRefusal> {
        label.bus.clear();
        let _ = label.bus.write_str(window.sender);
        label.step = Step::Child;
        self.send_individual(&mut label.request, window, child_method(place))
    }

    fn advance_label_at<const N: usize>(
        &mut self,
        label: &mut RequestLabelAt,
        name: &mut TextFixed<N>,
    ) -> Result<Reply, QueryRefusal> {
        let next = match label.step {
            Step::Child => self.take_label(label)?,
            Step::Role => self.take_label_role(label)?,
            Step::Name => return self.take_label_name(label, name),
        };
        let (step, question) = match next {
            EndIndividual::InProgress => return Ok(Reply::Pending),
            EndIndividual::Response(next) => next,
            EndIndividual::Unsuccessful => return Ok(Reply::Unavailable),
        };
        label.step = step;
        let source = ReferenceObject {
            sender: label.bus.as_str(),
            file_path: label.path.as_str(),
        };
        if matches!(step, Step::Role) {
            self.start_kept_individual(&mut label.request, source, question)?;
        } else {
            let (bus, path) = (source.sender, source.file_path);
            self.start_individual(&mut label.request, bus, path, question)?;
        }
        Ok(Reply::Pending)
    }

    fn is_label_public(&self, label: &RequestLabelAt) -> bool {
        let source = ReferenceObject {
            sender: label.bus.as_str(),
            file_path: label.path.as_str(),
        };
        !self.became_private(&label.request, source)
    }

    fn cancel_label_at(&mut self, label: &mut RequestLabelAt) {
        self.cancel_individual(&mut label.request);
    }
}

impl ServiceMirror {
    // Keep the path of the object, and ask what it is.
    fn take_label(
        &mut self,
        label: &mut RequestLabelAt,
    ) -> Result<EndIndividual<(Step, Query)>, QueryRefusal> {
        let (bus, path) = (label.bus.as_str(), &mut label.path);
        let reply =
            self.advance_individual(&mut label.request, |message| copy_path(message, bus, path))?;
        Ok(match reply {
            EndIndividual::InProgress => EndIndividual::InProgress,
            EndIndividual::Response(true) => EndIndividual::Response((Step::Role, Query::Role)),
            _ => EndIndividual::Unsuccessful,
        })
    }

    // Only a label gives the name that is asked for.
    fn take_label_role(
        &mut self,
        label: &mut RequestLabelAt,
    ) -> Result<EndIndividual<(Step, Query)>, QueryRefusal> {
        Ok(
            match self.advance_individual(&mut label.request, role_of)? {
                EndIndividual::InProgress => EndIndividual::InProgress,
                EndIndividual::Response(Role::Caption) => {
                    EndIndividual::Response((Step::Name, Query::TokenName))
                }
                _ => EndIndividual::Unsuccessful,
            },
        )
    }

    fn take_label_name<const N: usize>(
        &mut self,
        label: &mut RequestLabelAt,
        name: &mut TextFixed<N>,
    ) -> Result<Reply, QueryRefusal> {
        let reply =
            self.advance_individual(&mut label.request, |message| copy_name(message, name))?;
        Ok(match reply {
            EndIndividual::InProgress => Reply::Pending,
            EndIndividual::Response(true) if self.is_label_public(label) => Reply::Ready(()),
            _ => Reply::Unavailable,
        })
    }
}
