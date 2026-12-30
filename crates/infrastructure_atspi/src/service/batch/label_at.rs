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
            path: label.path.as_str(),
        };
        if matches!(step, Step::Role) {
            self.start_kept_individual(&mut label.request, source, question)?;
        } else {
            let (bus, path) = (source.sender, source.path);
            self.start_individual(&mut label.request, bus, path, question)?;
        }
        Ok(Reply::Pending)
    }

    fn is_label_public(&self, label: &RequestLabelAt) -> bool {
        let source = ReferenceObject {
            sender: label.bus.as_str(),
            path: label.path.as_str(),
        };
        // its name may be the one of a moment as a password
        self.stayed_public(&label.request, source)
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

#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::Instant;

    use infrastructure_dbus::{DirectoryPath, TypeUnique};

    use super::*;
    use crate::service::scripted::{APPLICATION, TIMEOUT, reader_with};
    use crate::tests_common::fake_peer::answer;
    use crate::tests_common::private_bus::BusPrivate;

    // Take a role as the answer of a question of its own.
    fn learn(service: &mut ServiceMirror, role: Role) {
        let question = service.mirror.new_question();
        let (bus, path) = (APPLICATION, "/label");
        service.mirror.expect_answers(question, bus, path);
        let label = service.mirror.edit(bus, path).unwrap();
        label.of_question(question).role(role.number());
    }

    // An application whose window has a label. It says when its name is asked, and waits to give it.
    fn window_with_label(asked: Sender<()>, allowed: Receiver<()>) -> (BusPrivate, ServiceMirror) {
        reader_with(move |call, stream| match call.member.as_str() {
            "GetChildAtIndex" => answer(stream, call.serial, Some("(so)"), |body| {
                body.open_structure().unwrap();
                body.write_string(APPLICATION).unwrap();
                body.write_path(DirectoryPath::new(b"/label").unwrap())
                    .unwrap();
                body.close_structure();
            }),
            "GetRole" => answer(stream, call.serial, Some("u"), |body| {
                body.write_u32(Role::Caption.number()).unwrap();
            }),
            _ => {
                asked.send(()).unwrap();
                allowed.recv().unwrap();
                answer(stream, call.serial, Some("v"), |body| {
                    body.open_variant(TypeUnique::new(b"s").unwrap()).unwrap();
                    body.write_string("hunter2").unwrap();
                    body.close_variant();
                });
            }
        })
    }

    // The word is the one of a label, unless it was a password while its name was on its way.
    #[test]
    fn a_name_of_a_moment_as_a_password_is_not_given() {
        for passes_by_password in [false, true] {
            let (asked, name_asked) = channel();
            let (allow, allowed) = channel();
            let (_bus, mut service) = window_with_label(asked, allowed);
            let window = ReferenceObject {
                sender: APPLICATION,
                path: "/window",
            };
            let (mut label, mut name) = (RequestLabelAt::new(), TextFixed::<64>::new());
            service.start_label_at(&mut label, window, 1).unwrap();
            let limit = Instant::now() + TIMEOUT;
            while name_asked.try_recv().is_err() {
                assert!(Instant::now() < limit, "the name is not asked");
                let reply = service.advance_label_at(&mut label, &mut name);
                assert_eq!(reply.unwrap(), Reply::Pending);
            }
            if passes_by_password {
                learn(&mut service, Role::FieldOfPassword);
            }
            learn(&mut service, Role::Caption);
            allow.send(()).unwrap();
            let reply = loop {
                match service.advance_label_at(&mut label, &mut name).unwrap() {
                    Reply::Pending => assert!(Instant::now() < limit, "the name does not come"),
                    reply => break reply,
                }
            };
            assert_eq!(reply == Reply::Ready(()), !passes_by_password);
            assert_eq!(service.is_label_public(&label), !passes_by_password);
        }
    }
}
