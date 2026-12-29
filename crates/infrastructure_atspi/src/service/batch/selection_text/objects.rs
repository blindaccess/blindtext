//! Asks an application what a selection has in each object of an editor.

use std::time::{Duration, Instant};

use domain::{PositionCursor, RangeText, Role, State, TextFixed, object_current};

use super::walk::{Need, Selected, Walk};
use super::{QuerySelectionText, RequestSelectionText, StateSelectionText, range_of, text_of};
use crate::batch::Query;
use crate::input_event::ReferenceObject;
use crate::mirror::{Question, table::option_flags};
use crate::service::IndexLink;
use crate::service::batch::hyperlink::{RequestLink, StateLink};
use crate::service::batch::individual_query::{EndIndividual, role_of};
use crate::service::{ErrorService, ServiceMirror};

/// How long a selection can take before it is told without its text.
const MAXIMUM_TIME: Duration = Duration::from_millis(400);

/// The answer that is on its way.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Rest,
    /// The next question had no room, so it is asked again.
    Unsent,
    Text,
    Object,
    Role,
    /// The selected part of an object, and whether it is a line of its own.
    Range(bool),
}

/// Whether an answer is still on its way, or the next question can go.
enum Turn {
    Wait,
    GoOn,
    /// An object that was being read is no longer what it was, and may be a password.
    Refuse,
}

/// The objects of a selection and the question that is being answered.
pub(super) struct ObjectsOfSelection {
    pub(super) walk: Walk,
    link: RequestLink,
    /// The number that the walk had before the object of the current mark was found.
    link_before: Option<IndexLink>,
    /// The question about the role of the object of the current mark.
    role: Question,
    step: Step,
    pub(super) deadline: Instant,
    /// The answers so far belong to another selection.
    is_new: bool,
    pub(super) is_finished: bool,
}

impl ObjectsOfSelection {
    pub(super) fn new_item() -> Self {
        Self {
            walk: Walk::new_item(),
            link: RequestLink::new_item(),
            link_before: None,
            role: Question::default(),
            step: Step::Rest,
            deadline: Instant::now(),
            is_new: false,
            is_finished: false,
        }
    }

    pub(super) fn is_active(&self) -> bool {
        self.step != Step::Rest
    }

    // Keep which answer comes now, or that the question waits for room. Tells whether it was sent.
    fn note_sent(&mut self, step: Step, refusal: Option<&ErrorService>) -> bool {
        self.step = match refusal {
            Some(refusal) if refusal.lacks_room() => Step::Unsent,
            _ => step,
        };
        refusal.is_none()
    }

    // There was no room for a question about the object of the mark, so it is looked for again.
    fn ask_object_again(&mut self) {
        self.walk.note_link(self.link_before);
        self.step = Step::Unsent;
    }

    // Give what was read, whole or not.
    fn finish(&mut self) -> StateSelectionText {
        self.step = Step::Rest;
        self.is_finished = true;
        StateSelectionText::Content
    }
}

impl ServiceMirror {
    /// Whether the text of an object can have others inside it, as in an editor or a page.
    #[must_use]
    pub fn has_text_of_objects(&self, bus: &str, file_path: &str) -> bool {
        let mirror = self.mirror();
        mirror
            .id_de(bus, file_path)
            .and_then(|id| mirror.accessible_object(id))
            .is_some_and(|view| {
                !view.obsolete(option_flags::OBSOLETE_ROLE | option_flags::OBSOLETE_STATES)
                    && object_current(view.states)
                    && (view.role == Role::DocumentWeb || view.states.includes(State::Editable))
            })
    }

    // Read this range of the focus and what its objects have selected.
    pub(super) fn start_objects(&mut self, request: &mut RequestSelectionText, range: RangeText) {
        let objects = &mut *request.objects;
        objects.walk.begin(request.file_path.as_str(), range);
        objects.deadline = Instant::now() + MAXIMUM_TIME;
        (objects.is_new, objects.is_finished) = (true, false);
        // The first question is about text, so there is nothing to write yet.
        self.ask_objects(request, &mut TextFixed::<1>::new_item());
    }

    // Take the answer that came and ask what follows.
    pub(super) fn advance_objects<const N: usize>(
        &mut self,
        request: &mut RequestSelectionText,
        out: &mut TextFixed<N>,
    ) -> Result<StateSelectionText, ErrorService> {
        if std::mem::take(&mut request.objects.is_new) {
            out.clear();
        }
        if Instant::now() >= request.objects.deadline {
            // The user no longer waits for the answer that is on its way.
            self.cancel_link(&mut request.objects.link);
            self.cancel_individual(&mut request.individual);
            request.objects.walk.give_up();
            if self.left_a_private_object(request) {
                out.clear();
                request.objects.step = Step::Rest;
                return Ok(StateSelectionText::Unsuccessful);
            }
            return Ok(request.objects.finish());
        }
        let mut turn = self.take_answer(request, out)?;
        if self.left_a_private_object(request) {
            self.cancel_link(&mut request.objects.link);
            self.cancel_individual(&mut request.individual);
            turn = Turn::Refuse;
        }
        Ok(match turn {
            Turn::Wait => StateSelectionText::InProgress,
            Turn::GoOn => self.ask_objects(request, out),
            Turn::Refuse => {
                out.clear();
                request.objects.step = Step::Rest;
                request.objects.walk.give_up();
                StateSelectionText::Unsuccessful
            }
        })
    }

    // Tell whether an object that already gave its text, whole or in part, may be private now.
    fn left_a_private_object(&self, request: &RequestSelectionText) -> bool {
        let bus = request.bus.as_str();
        let walk = &request.objects.walk;
        walk.left()
            .chain(walk.roles())
            .any(|(role, path)| self.mirror.took_private_role(role, bus, path))
    }

    fn take_answer<const N: usize>(
        &mut self,
        request: &mut RequestSelectionText,
        out: &mut TextFixed<N>,
    ) -> Result<Turn, ErrorService> {
        match request.objects.step {
            Step::Rest | Step::Unsent => Ok(Turn::GoOn),
            Step::Text => self.take_text(request, out),
            Step::Object => self.take_object(request, out),
            Step::Role => self.take_role(request, out),
            Step::Range(is_block) => self.take_range(request, is_block, out),
        }
    }

    // Ask for what the walk needs. If nothing is left, or it takes too long, that is all.
    fn ask_objects<const N: usize>(
        &mut self,
        request: &mut RequestSelectionText,
        out: &mut TextFixed<N>,
    ) -> StateSelectionText {
        let need = request.objects.walk.need(out);
        let is_asked = match need {
            Need::Nothing => return request.objects.finish(),
            _ if Instant::now() >= request.objects.deadline => false,
            Need::Text(range) => self.ask_text(request, range),
            Need::Object(place) => self.ask_object(request, place),
        };
        if is_asked || request.objects.step == Step::Unsent {
            return StateSelectionText::InProgress;
        }
        request.objects.walk.give_up();
        request.objects.finish()
    }

    fn ask_text(&mut self, request: &mut RequestSelectionText, range: RangeText) -> bool {
        let source = ReferenceObject {
            sender: request.bus.as_str(),
            file_path: request.objects.walk.path(),
        };
        let Ok(method) = QuerySelectionText::Content(range).method() else {
            return false;
        };
        let sent = self.send_individual(&mut request.individual, source, method);
        request.objects.note_sent(Step::Text, sent.as_ref().err())
    }

    // Ask for the object of a mark by its number, or by its place if it is the first one.
    fn ask_object(&mut self, request: &mut RequestSelectionText, place: usize) -> bool {
        let objects = &mut *request.objects;
        let source = ReferenceObject {
            sender: request.bus.as_str(),
            file_path: objects.walk.path(),
        };
        if let Some(index) = objects.walk.link() {
            let sent = self.start_link_object(&mut objects.link, source, index);
            return objects.note_sent(Step::Object, sent.as_ref().err());
        }
        let Ok(offset) = PositionCursor::new_instance(place, place) else {
            return false;
        };
        match self.start_link_object_at_offset(&mut objects.link, source, offset) {
            Ok(false) => false,
            sent => objects.note_sent(Step::Object, sent.as_ref().err()),
        }
    }

    fn take_text<const N: usize>(
        &mut self,
        request: &mut RequestSelectionText,
        out: &mut TextFixed<N>,
    ) -> Result<Turn, ErrorService> {
        let bus = request.bus.as_str();
        let mut roles = request.objects.walk.roles();
        if roles.any(|(role, path)| self.mirror.may_be_protected(role, bus, path)) {
            self.cancel_individual(&mut request.individual);
            return Ok(Turn::Refuse);
        }
        drop(roles);
        let walk = &mut request.objects.walk;
        let reply = self.advance_individual(&mut request.individual, |message| {
            text_of(message).map(|text| walk.take_text(text, out))
        })?;
        match reply {
            EndIndividual::InProgress => return Ok(Turn::Wait),
            EndIndividual::Response(Some(())) => {}
            _ => request.objects.walk.give_up(),
        }
        Ok(Turn::GoOn)
    }

    // The object of a mark can only be read if it is known what it is.
    fn take_object<const N: usize>(
        &mut self,
        request: &mut RequestSelectionText,
        out: &mut TextFixed<N>,
    ) -> Result<Turn, ErrorService> {
        let objects = &mut *request.objects;
        match self.advance_link(&mut objects.link, &mut TextFixed::<1>::new_item())? {
            StateLink::InProgress => return Ok(Turn::Wait),
            StateLink::Unsuccessful => {
                objects.walk.pass_unreadable(out);
                return Ok(Turn::GoOn);
            }
            StateLink::Completed => {
                objects.link_before = objects.walk.link();
                objects.walk.note_link(objects.link.item_index());
            }
        }
        let (bus, path) = (request.bus.as_str(), objects.link.path_anchor());
        objects.role = self.mirror.new_question();
        self.mirror.expect_answers(objects.role, bus, path);
        if let Some(role) = self.known_role(bus, path) {
            return Ok(self.ask_range(request, role, out));
        }
        objects.step = Step::Role;
        match self.start_individual(&mut request.individual, bus, path, Query::Role) {
            Ok(()) => return Ok(Turn::Wait),
            Err(refusal) if refusal.lacks_room() => objects.ask_object_again(),
            Err(_) => objects.walk.pass_unreadable(out),
        }
        Ok(Turn::GoOn)
    }

    fn take_role<const N: usize>(
        &mut self,
        request: &mut RequestSelectionText,
        out: &mut TextFixed<N>,
    ) -> Result<Turn, ErrorService> {
        let role = match self.advance_individual(&mut request.individual, role_of)? {
            EndIndividual::InProgress => return Ok(Turn::Wait),
            EndIndividual::Response(role) => role,
            EndIndividual::Unsuccessful => Role::Unknown,
        };
        Ok(self.ask_range(request, role, out))
    }

    // Tell whether the object of the current mark may be a password since it was asked.
    fn may_be_protected(&self, request: &RequestSelectionText) -> bool {
        let objects = &request.objects;
        let (bus, path) = (request.bus.as_str(), objects.link.path_anchor());
        self.mirror.may_be_protected(objects.role, bus, path)
    }

    // Ask for the selected part of the object, unless it is protected.
    fn ask_range<const N: usize>(
        &mut self,
        request: &mut RequestSelectionText,
        role: Role,
        out: &mut TextFixed<N>,
    ) -> Turn {
        let is_public = !role.is_private() && !self.may_be_protected(request);
        let objects = &mut *request.objects;
        let source = ReferenceObject {
            sender: request.bus.as_str(),
            file_path: objects.link.path_anchor(),
        };
        let method = QuerySelectionText::FirstRange.method().ok();
        let sent = method
            .filter(|_| is_public)
            .map(|method| self.send_individual(&mut request.individual, source, method));
        match sent {
            Some(Ok(())) => {
                objects.step = Step::Range(is_line(role));
                return Turn::Wait;
            }
            Some(Err(refusal)) if refusal.lacks_room() => objects.ask_object_again(),
            _ => objects.walk.pass_unreadable(out),
        }
        Turn::GoOn
    }

    fn take_range<const N: usize>(
        &mut self,
        request: &mut RequestSelectionText,
        is_block: bool,
        out: &mut TextFixed<N>,
    ) -> Result<Turn, ErrorService> {
        let reply = self.advance_individual(&mut request.individual, range_of)?;
        let is_protected = self.may_be_protected(request);
        let objects = &mut *request.objects;
        match reply {
            EndIndividual::InProgress => return Ok(Turn::Wait),
            EndIndividual::Response(Some(range)) if !is_protected => {
                let object = Selected {
                    path: objects.link.path_anchor(),
                    range,
                    is_block,
                    role: Some(objects.role),
                };
                objects.walk.enter(&object, out);
            }
            _ => objects.walk.pass_unreadable(out),
        }
        Ok(Turn::GoOn)
    }

    fn known_role(&self, bus: &str, file_path: &str) -> Option<Role> {
        let mirror = self.mirror();
        let view = mirror.accessible_object(mirror.id_de(bus, file_path)?)?;
        (!view.obsolete(option_flags::OBSOLETE_ROLE)).then_some(view.role)
    }

    // Forget the answers that are on their way.
    pub(super) fn cancel_objects(&mut self, objects: &mut ObjectsOfSelection) {
        self.cancel_link(&mut objects.link);
        objects.step = Step::Rest;
        objects.is_finished = false;
    }
}

// Links, images and formatted words go on in the same line.
fn is_line(role: Role) -> bool {
    !matches!(
        role,
        Role::Link
            | Role::TextStatic
            | Role::TextContent
            | Role::AccessibleImage
            | Role::Subscript
            | Role::Superscript
            | Role::TextInserted
            | Role::TextDeleted
            | Role::Highlighted
            | Role::Suggestion
    )
}
