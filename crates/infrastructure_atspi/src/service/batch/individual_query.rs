//! Reusable transport for individual asynchronous queries.

use std::time::{Duration, Instant};

use domain::Role;
use infrastructure_dbus::{Amount, EndRequest, ErrorCable, MessageText};

use crate::batch::{ArgumentsBatch, Query};
use crate::input_event::ReferenceObject;
use crate::mirror::Question;
use crate::service::{ErrorService, ServiceMirror, connections::DirectConnectionId};
use crate::session::{BatchInFlight, ErrorSession, RequestBatch};

use super::requests::session_for;

pub(super) enum EndIndividual<T> {
    InProgress,
    Response(T),
    Unsuccessful,
}

impl<T> EndIndividual<Option<T>> {
    // An answer that cannot be read is worth the same as none.
    pub(super) fn readable(self) -> EndIndividual<T> {
        match self {
            Self::InProgress => EndIndividual::InProgress,
            Self::Response(Some(value)) => EndIndividual::Response(value),
            Self::Response(None) | Self::Unsuccessful => EndIndividual::Unsuccessful,
        }
    }
}

pub(super) struct RequestIndividual {
    batch: BatchInFlight,
    straight: Option<DirectConnectionId>,
    upper_bound: Instant,
    active_state: bool,
    /// The application answered that it cannot say it.
    is_refused: bool,
    wide_reply: bool,
    /// The number of the question whose answer the mirror keeps.
    pub(super) question: Question,
}

/// What is on its way about the name of an object.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum NameStep {
    Role,
    Name,
    /// The object is private, so its name is not asked.
    Refused,
}

#[derive(Clone, Copy)]
pub(super) struct MethodIndividual<'a> {
    pub interface: &'static str,
    pub member: &'static str,
    pub call_arguments: ArgumentsBatch<'a>,
}

impl RequestIndividual {
    pub(super) fn new() -> Self {
        Self {
            batch: BatchInFlight::for_a_request(),
            straight: None,
            upper_bound: Instant::now(),
            active_state: false,
            is_refused: false,
            wide_reply: false,
            question: Question::default(),
        }
    }

    // Choose the shared bus when a reply may not fit the direct connection.
    pub(super) const fn expect_wide_reply(&mut self, wide: bool) {
        self.wide_reply = wide;
    }

    pub(super) const fn active_state(&self) -> bool {
        self.active_state
    }

    // Whether the last question was refused, instead of being left without an answer.
    pub(super) const fn is_refused(&self) -> bool {
        self.is_refused
    }
}

// What GTK 4 answers about a child that does not exist: its own error of an argument that is not
// valid, without a name of the bus.
const MISSING_CHILD: &str = "org.gtk.GDBus.UnmappedGError.Quark._g_2dio_2derror_2dquark.Code13";

// Tell whether the application refused a question, and it is not that it could not answer it.
fn refuses(end_point: EndRequest, message: &Result<MessageText<'_>, ErrorCable>) -> bool {
    let (EndRequest::ErrorRemote, Ok(message)) = (end_point, message) else {
        return false;
    };
    let name = message.masthead().data_fields.name_error;
    name.and_then(|name| name.spoken_text().ok())
        .is_some_and(|name| name == MISSING_CHILD)
}

// Read an answer that has to be one value and nothing else. With another one it is of another method.
pub(super) fn only_value<'a>(message: &MessageText<'a>) -> Option<Amount<'a>> {
    let mut values = message.input_values();
    let first = values.next()?.ok()?;
    values.next().is_none().then_some(first)
}

// Read the answer about a role.
pub(super) fn read_role(message: &MessageText<'_>) -> Option<Role> {
    match only_value(message)? {
        Amount::U32(role) => Some(Role::from_value(role)),
        _ => None,
    }
}

// The role of an answer. One that cannot be read is of an object that nobody knows.
pub(super) fn role_of(message: &MessageText<'_>) -> Role {
    read_role(message).unwrap_or(Role::Unknown)
}

// The method that answers a query of the plan.
pub(super) fn method_of(search_query: Query) -> MethodIndividual<'static> {
    MethodIndividual {
        interface: search_query.interface(),
        member: search_query.member(),
        call_arguments: search_query.call_arguments(),
    }
}

impl ErrorService {
    /// Whether a question was not sent only because too many others wait for their answer.
    #[must_use]
    pub const fn lacks_room(&self) -> bool {
        matches!(
            self,
            Self::Session(ErrorSession::WithoutResponse(EndRequest::Denied))
        )
    }
}

impl ServiceMirror {
    // Ask for something that the mirror will keep, so the events that come meanwhile are noted.
    pub(super) fn start_kept_individual(
        &mut self,
        request: &mut RequestIndividual,
        source: ReferenceObject<'_>,
        search_query: Query,
    ) -> Result<(), ErrorService> {
        self.expect_individual(request, source);
        self.start_individual(request, source.sender, source.file_path, search_query)
    }

    // The same question, with the time that a busy application may need.
    pub(super) fn start_patient_individual(
        &mut self,
        request: &mut RequestIndividual,
        source: ReferenceObject<'_>,
        search_query: Query,
    ) -> Result<(), ErrorService> {
        self.expect_individual(request, source);
        let method = method_of(search_query);
        self.send_individual_with_timeout(request, source, method, super::PATIENT_TIMEOUT)
    }

    // Ask for the name of an object that may be private. Its role is asked first if nobody knows it.
    pub(super) fn start_public_name(
        &mut self,
        request: &mut RequestIndividual,
        source: ReferenceObject<'_>,
    ) -> Result<NameStep, ErrorService> {
        match self.mirror.current_role(source.sender, source.file_path) {
            Some(role) if role.is_private() => {
                self.cancel_individual(request);
                Ok(NameStep::Refused)
            }
            Some(_) => {
                self.start_kept_individual(request, source, Query::TokenName)?;
                Ok(NameStep::Name)
            }
            None => {
                self.start_kept_individual(request, source, Query::Role)?;
                Ok(NameStep::Role)
            }
        }
    }

    // Take the role that came, and ask for the name of a public object.
    pub(super) fn follow_public_name(
        &mut self,
        request: &mut RequestIndividual,
        source: ReferenceObject<'_>,
    ) -> Result<EndIndividual<NameStep>, ErrorService> {
        // a role that cannot be read does not say that the object is private
        let role = match self.advance_individual(request, read_role)?.readable() {
            EndIndividual::InProgress => return Ok(EndIndividual::InProgress),
            EndIndividual::Unsuccessful => return Ok(EndIndividual::Unsuccessful),
            EndIndividual::Response(role) => role,
        };
        if role.is_private() || self.became_private(request, source) {
            return Ok(EndIndividual::Response(NameStep::Refused));
        }
        self.start_individual(request, source.sender, source.file_path, Query::TokenName)?;
        Ok(EndIndividual::Response(NameStep::Name))
    }

    // Tell whether an object may be private, or gone, since the question about it.
    pub(super) fn became_private(
        &self,
        request: &RequestIndividual,
        source: ReferenceObject<'_>,
    ) -> bool {
        let (bus, path) = (source.sender, source.file_path);
        self.mirror.may_be_protected(request.question, bus, path)
    }

    // Tell whether the text that an object gave can be said: it is public, and it was all the time
    // since the question, because its answer may be the one of a moment as a password.
    pub(super) fn stayed_public(
        &self,
        request: &RequestIndividual,
        source: ReferenceObject<'_>,
    ) -> bool {
        let (bus, path) = (source.sender, source.file_path);
        !self.became_private(request, source)
            && !self.mirror.took_private_role(request.question, bus, path)
    }

    pub(super) fn expect_individual(
        &mut self,
        request: &mut RequestIndividual,
        source: ReferenceObject<'_>,
    ) {
        request.question = self.mirror.new_question();
        self.mirror
            .expect_answers(request.question, source.sender, source.file_path);
    }

    pub(super) fn start_individual(
        &mut self,
        request: &mut RequestIndividual,
        bus: &str,
        file_path: &str,
        search_query: Query,
    ) -> Result<(), ErrorService> {
        self.send_individual(
            request,
            ReferenceObject {
                sender: bus,
                file_path,
            },
            method_of(search_query),
        )
    }

    // Give the application the time of one without history: it may be busy, not silent.
    pub(super) fn send_individual(
        &mut self,
        request: &mut RequestIndividual,
        accessible_object: ReferenceObject<'_>,
        method: MethodIndividual<'_>,
    ) -> Result<(), ErrorService> {
        let deadline = self.configuration.timeout_batch;
        self.send_individual_with_timeout(request, accessible_object, method, deadline)
    }

    // Send a query with the timeout selected by its caller.
    pub(super) fn send_individual_with_timeout(
        &mut self,
        request: &mut RequestIndividual,
        accessible_object: ReferenceObject<'_>,
        method: MethodIndividual<'_>,
        deadline: Duration,
    ) -> Result<(), ErrorService> {
        self.cancel_individual(request);
        let bus = accessible_object.sender;
        if self.mirror.application_layer(bus).is_none() {
            return Err(crate::mirror::ErrorMirror::ApplicationUnknown.into());
        }
        let straight = self.id_direct(bus).filter(|_| !request.wide_reply);
        let session = session_for(&mut self.bus, &mut self.direct_routes, straight)
            .ok_or(ErrorSession::WithoutResponse(EndRequest::ClosedState))?;
        let requests = [RequestBatch {
            destination: Some(bus),
            file_path: accessible_object.file_path.as_bytes(),
            interface: method.interface,
            member: method.member,
            call_arguments: method.call_arguments,
        }];
        session.open_batch(&mut request.batch, &requests, deadline)?;
        if request.batch.delivered_items() == 0 {
            return Err(ErrorSession::WithoutResponse(EndRequest::Denied).into());
        }
        request.straight = straight;
        request.upper_bound = Instant::now() + deadline;
        request.active_state = true;
        request.is_refused = false;
        Ok(())
    }

    pub(super) fn advance_individual<T>(
        &mut self,
        request: &mut RequestIndividual,
        mut read_from: impl FnMut(&MessageText<'_>) -> T,
    ) -> Result<EndIndividual<T>, ErrorService> {
        if !request.active_state {
            return Ok(EndIndividual::Unsuccessful);
        }
        let Some(session) = session_for(&mut self.bus, &mut self.direct_routes, request.straight)
        else {
            request.active_state = false;
            return Ok(EndIndividual::Unsuccessful);
        };
        let mut outcome = EndIndividual::Unsuccessful;
        let is_refused = &mut request.is_refused;
        session.collect_batch(&mut request.batch, |_, end_point, correspondence| {
            *is_refused = refuses(end_point, correspondence);
            if let (EndRequest::Response, Ok(correspondence)) = (end_point, correspondence) {
                outcome = EndIndividual::Response(read_from(correspondence));
            }
        })?;
        if request.batch.completed_record(1) {
            request.active_state = false;
            return Ok(outcome);
        }
        if Instant::now() > request.upper_bound {
            session.cancel_batch(&mut request.batch);
            request.active_state = false;
            return Ok(EndIndividual::Unsuccessful);
        }
        Ok(EndIndividual::InProgress)
    }

    // Wait for a reply on the route that owns this request.
    pub(super) fn wait_individual(
        &mut self,
        request: &RequestIndividual,
        patience: Duration,
    ) -> bool {
        let limit = request.upper_bound.min(Instant::now() + patience);
        request.active_state
            && session_for(&mut self.bus, &mut self.direct_routes, request.straight)
                .is_some_and(|session| session.wait_results(limit).unwrap_or(false))
    }

    /// Cancels the request and discards its later replies.
    pub(super) fn cancel_individual(&mut self, request: &mut RequestIndividual) {
        if !request.active_state {
            return;
        }
        request.active_state = false;
        if let Some(session) = session_for(&mut self.bus, &mut self.direct_routes, request.straight)
        {
            session.cancel_batch(&mut request.batch);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod test_suite {
    use infrastructure_dbus::{
        DataFields, DirectoryPath, Flags, MethodSignature, OrderBytes, StringValue, TypeMessage,
        TypeUnique, Writer, WriterMessage,
    };

    use super::*;

    pub(crate) fn response_relations(groups: &[(u32, &[(&str, &str)])]) -> Vec<u8> {
        let mut bytes = vec![0; 2048];
        let data_fields = DataFields {
            serial_response: Some(1),
            signature: Some(MethodSignature::new(b"a(ua(so))").unwrap()),
            ..DataFields::default()
        };
        let mut correspondence = WriterMessage::new(
            &mut bytes,
            OrderBytes::Small,
            (TypeMessage::ReturnMethod, Flags::default()),
            1,
            &data_fields,
        )
        .unwrap();
        let message_body = correspondence.message_body();
        let listing = message_body
            .open_list(TypeUnique::new(b"(ua(so))").unwrap())
            .unwrap();
        for (value_type, destinations) in groups {
            message_body.open_structure().unwrap();
            message_body.write_u32(*value_type).unwrap();
            let destinations_mark = message_body
                .open_list(TypeUnique::new(b"(so)").unwrap())
                .unwrap();
            for (bus, file_path) in *destinations {
                message_body.open_structure().unwrap();
                message_body.write_string(bus).unwrap();
                message_body
                    .write_path(DirectoryPath::new(file_path.as_bytes()).unwrap())
                    .unwrap();
                message_body.close_structure();
            }
            message_body.close_list(destinations_mark).unwrap();
            message_body.close_structure();
        }
        message_body.close_list(listing).unwrap();
        correspondence.complete().unwrap().to_vec()
    }

    // Build an answer with the values of its signature, or an error with a name.
    pub(in super::super) fn answer(
        signature: &str,
        error: Option<&str>,
        write: impl FnOnce(&mut Writer<'_>),
    ) -> Vec<u8> {
        let mut bytes = vec![0; 1024];
        let data_fields = DataFields {
            serial_response: Some(1),
            name_error: error.map(StringValue::of_text),
            signature: Some(MethodSignature::new(signature.as_bytes()).unwrap()),
            ..DataFields::default()
        };
        let kind = error.map_or(TypeMessage::ReturnMethod, |_| TypeMessage::Error);
        let flags = Flags::default();
        let mut message = WriterMessage::new(
            &mut bytes,
            OrderBytes::Small,
            (kind, flags),
            1,
            &data_fields,
        )
        .unwrap();
        write(message.message_body());
        message.complete().unwrap().to_vec()
    }

    // The length of a text read as a number would be a public role.
    #[test]
    fn a_role_is_one_number_and_nothing_else() {
        let paragraph = Role::Paragraph.input_value();
        let text = "a".repeat(paragraph as usize);
        let role = |bytes: &[u8]| role_of(&MessageText::decode_message(bytes).unwrap());
        let number = answer("u", None, |body| body.write_u32(paragraph).unwrap());
        assert_eq!(role(&number), Role::Paragraph);
        let string = answer("s", None, |body| body.write_string(&text).unwrap());
        assert_eq!(role(&string), Role::Unknown);
        let two = answer("uu", None, |body| {
            body.write_u32(paragraph).unwrap();
            body.write_u32(paragraph).unwrap();
        });
        assert_eq!(role(&two), Role::Unknown);
        assert_eq!(role(&answer("", None, |_| {})), Role::Unknown);
    }

    // An answer of another method may begin with what was expected.
    #[test]
    fn an_answer_with_more_values_is_not_read() {
        let first = |signature, write: fn(&mut Writer<'_>)| {
            let bytes = answer(signature, None, write);
            let message = MessageText::decode_message(&bytes).unwrap();
            only_value(&message).is_some()
        };
        assert!(first("s", |body| body.write_string("click").unwrap()));
        assert!(!first("ss", |body| {
            body.write_string("click").unwrap();
            body.write_string("").unwrap();
        }));
        assert!(!first("", |_| {}));
        // and it is worth the same as no answer, so it is asked again
        let end = EndIndividual::Response(None::<Role>).readable();
        assert!(matches!(end, EndIndividual::Unsuccessful));
        let end = EndIndividual::Response(Some(Role::Link)).readable();
        assert!(matches!(end, EndIndividual::Response(Role::Link)));
    }

    // Only GTK says with an error that there is no such child. Any other one is a failure.
    #[test]
    fn an_error_is_a_refusal_only_from_gtk() {
        for (name, expected) in [
            (MISSING_CHILD, true),
            (
                "org.gtk.GDBus.UnmappedGError.Quark._g_2dio_2derror_2dquark.Code24",
                false,
            ),
            ("org.freedesktop.DBus.Error.Failed", false),
            ("org.freedesktop.DBus.Error.NoReply", false),
        ] {
            let bytes = answer("", Some(name), |_| {});
            let message = MessageText::decode_message(&bytes);
            assert_eq!(
                refuses(EndRequest::ErrorRemote, &message),
                expected,
                "{name}"
            );
            assert!(!refuses(EndRequest::Response, &message));
        }
    }
}
