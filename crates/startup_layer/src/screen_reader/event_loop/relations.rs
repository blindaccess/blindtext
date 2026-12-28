//! Sources of second-part text, with a fixed request per source.

mod option_position;
mod plan;
mod row_name;
mod typo;
mod web_position;

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use domain::{
    AccessibleObject, GroupPosition, ObjectId, SourcesSpoken, State, TextFixed, sources_spoken_iter,
};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::attributes::Relation;
use infrastructure_atspi::service::{RelatedNameState, RequestNameRelated, ServiceMirror};
use messages::speak_focus::MAXIMUM_BYTES_NAME;

use super::CAPACITY_REFERENCE;
use super::batch::web_metadata::window_without_word;
use super::inverse_label::LabelInverse;
use super::logical_level::LevelLogical;
use plan::RelationPlan;
use row_name::RowName;
pub(super) use row_name::is_unnamed_row;
pub(super) use typo::PLACE_OF_WORD;
use typo::Typo;

const TIMEOUT_RELATIONS: Duration = Duration::from_millis(50);

type TextContent = TextFixed<MAXIMUM_BYTES_NAME>;

pub(super) struct RelationsSpoken {
    origin_state: Option<ObjectId>,
    deadline: Option<Instant>,
    object_name: SourceState,
    details: SourceState,
    error: SourceState,
    item_position: Option<GroupPosition>,
    tier: LevelLogical,
    inverse_label: LabelInverse,
    row_name: RowName,
    typo: Typo,
}

struct SourceState {
    request: RequestNameRelated,
    spoken_text: TextContent,
    pending: bool,
}

impl SourceState {
    fn new_instance() -> Self {
        Self {
            request: RequestNameRelated::new_item(),
            spoken_text: TextContent::new_item(),
            pending: false,
        }
    }

    fn launch(&mut self, service: &mut ServiceMirror, destination: Option<&Destination>) {
        let Some(destination) = destination else {
            return;
        };
        if self.read_mirror(service, destination) {
            return;
        }
        self.pending = service
            .start_name_related(
                &mut self.request,
                destination.bus.as_str(),
                destination.file_path.as_str(),
            )
            .is_ok();
    }

    fn read_mirror(&mut self, service: &ServiceMirror, destination: &Destination) -> bool {
        let mirror = service.mirror();
        let object_name = mirror
            .id_de(destination.bus.as_str(), destination.file_path.as_str())
            .and_then(|id| mirror.accessible_object(id))
            .filter(|view| !view.defunct())
            .and_then(|view| view.as_domain().object_name);
        let Some(object_name) = object_name else {
            return false;
        };
        let _ = self.spoken_text.write_str(object_name);
        true
    }

    fn move_ahead(&mut self, service: &mut ServiceMirror) {
        if !self.pending {
            return;
        }
        match service.advance_name_related(&mut self.request, &mut self.spoken_text) {
            Ok(RelatedNameState::InProgress) => {}
            Ok(RelatedNameState::Completed) => self.pending = false,
            Ok(RelatedNameState::Unsuccessful) | Err(_) => {
                self.spoken_text.clear();
                self.cancel(service);
            }
        }
    }

    fn cancel(&mut self, service: &mut ServiceMirror) {
        if self.pending {
            service.cancel_name_related(&mut self.request);
            self.pending = false;
        }
    }

    fn spoken_text(&self) -> Option<&str> {
        let spoken_text = self.spoken_text.as_str().trim();
        (!spoken_text.is_empty()).then_some(spoken_text)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Destination {
    pub(super) bus: TextFixed<CAPACITY_REFERENCE>,
    pub(super) file_path: TextFixed<CAPACITY_REFERENCE>,
}

impl Destination {
    pub(super) const fn new_item() -> Self {
        Self {
            bus: TextFixed::new_item(),
            file_path: TextFixed::new_item(),
        }
    }

    pub(super) fn desde(reference: ReferenceObject<'_>) -> Option<Self> {
        let mut destination = Self::new_item();
        destination.bus.write_str(reference.sender).ok()?;
        destination.file_path.write_str(reference.file_path).ok()?;
        (!destination.bus.trimmed() && !destination.file_path.trimmed()).then_some(destination)
    }

    pub(super) fn reference(&self) -> ReferenceObject<'_> {
        ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        }
    }
}

impl PartialEq for Destination {
    fn eq(&self, other_item: &Self) -> bool {
        self.reference() == other_item.reference()
    }
}

impl Eq for Destination {}

fn destination(relation: Relation<'_>) -> Option<Destination> {
    Destination::desde(ReferenceObject {
        sender: relation.bus,
        file_path: relation.file_path,
    })
}

impl RelationsSpoken {
    pub(super) fn new_items() -> Self {
        Self {
            origin_state: None,
            deadline: None,
            object_name: SourceState::new_instance(),
            details: SourceState::new_instance(),
            error: SourceState::new_instance(),
            item_position: None,
            tier: LevelLogical::new_item(),
            inverse_label: LabelInverse::new_instance(),
            row_name: RowName::new_item(),
            typo: Typo::new_item(),
        }
    }

    pub(super) fn clean_up(&mut self) {
        self.origin_state = None;
        self.deadline = None;
        self.object_name.spoken_text.clear();
        self.details.spoken_text.clear();
        self.error.spoken_text.clear();
        self.item_position = None;
        self.tier.clean_up();
        self.typo.clear();
    }

    // Collects destinations from the mirror and starts the queries still needed.
    pub(super) fn launch(
        &mut self,
        service: &mut ServiceMirror,
        bus: &str,
        file_path: &str,
        only_error: bool,
    ) {
        let mirror = service.mirror();
        let Some(view) = mirror
            .id_de(bus, file_path)
            .and_then(|id| mirror.accessible_object(id))
        else {
            return;
        };
        let reference = ReferenceObject {
            sender: bus,
            file_path,
        };
        let window = (!only_error)
            .then(|| window_without_word(mirror, view.id))
            .flatten();
        let plan = self.plan_relations(mirror, view, reference, only_error);
        if let Some(plan) = plan {
            self.launch_plan(service, reference, &plan);
        }
        if let Some(window) = window {
            self.typo.launch(service, &window);
        }
        self.deadline = (!self.finished_operations()).then(|| Instant::now() + TIMEOUT_RELATIONS);
    }

    // Ask for the text of each source of the focus.
    fn launch_plan(
        &mut self,
        service: &mut ServiceMirror,
        reference: ReferenceObject<'_>,
        plan: &RelationPlan,
    ) {
        self.object_name
            .launch(service, plan.destinations.object_name.as_ref());
        self.inverse_label
            .launch(service, plan.accessible_label.as_ref());
        if plan.unnamed_row {
            self.row_name.launch(service, reference);
        }
        self.details
            .launch(service, plan.destinations.details.as_ref());
        self.error
            .launch(service, plan.destinations.message_error.as_ref());
        self.tier.launch(service, reference, plan.parent.as_ref());
    }

    pub(super) fn move_ahead(&mut self, service: &mut ServiceMirror) -> bool {
        self.object_name.move_ahead(service);
        self.details.move_ahead(service);
        self.error.move_ahead(service);
        self.typo.move_ahead(service);
        self.row_name
            .move_ahead(service, &mut self.object_name.spoken_text);
        // an answer that has already come counts, however late the reader looks at it
        self.tier.move_ahead(service);
        if let Some(accessible_label) = self.inverse_label.move_ahead(service, self.origin_state) {
            self.object_name.launch(service, Some(&accessible_label));
            self.object_name.move_ahead(service);
        }
        if self
            .deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            // only the text of a row tells it from the ones beside it, so it has more time
            self.cancel_sources(service);
            let until = self.row_name.deadline();
            self.deadline = until.filter(|until| Instant::now() < *until);
            if self.deadline.is_none() {
                self.row_name.cancel(service);
            }
        }
        if self.finished_operations() {
            self.deadline = None;
            return true;
        }
        false
    }

    pub(super) const fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    pub(super) fn finished_operations(&self) -> bool {
        !(self.object_name.pending
            || self.details.pending
            || self.error.pending
            || self.tier.pending()
            || self.inverse_label.pending()
            || self.row_name.pending()
            || self.typo.pending())
    }

    pub(super) fn cancel(&mut self, service: &mut ServiceMirror) {
        self.cancel_sources(service);
        self.row_name.cancel(service);
    }

    // Stop asking everything but the text of a row.
    fn cancel_sources(&mut self, service: &mut ServiceMirror) {
        self.object_name.cancel(service);
        self.details.cancel(service);
        self.error.cancel(service);
        self.tier.cancel(service);
        self.inverse_label.cancel(service);
        self.typo.cancel(service);
    }

    pub(super) fn tier(&self, accessible_object: ObjectId) -> Option<usize> {
        self.tier
            .input_value()
            .filter(|_| self.origin_state == Some(accessible_object))
    }

    // The word of a spelling window, if it had to be asked for.
    pub(super) fn typo(&self) -> Option<&str> {
        self.typo.word()
    }

    // Return the name that the relations gave to this object.
    pub(super) fn name_of(&self, accessible_object: ObjectId) -> Option<&str> {
        self.object_name
            .spoken_text()
            .filter(|_| self.origin_state == Some(accessible_object))
    }

    /// Tells whether the label before this object is known to be of another one.
    pub(super) fn denies_label(&self, accessible_object: ObjectId) -> bool {
        self.inverse_label.denies(accessible_object)
    }

    pub(super) fn finish_work<'a>(
        &'a self,
        accessible_object: &mut AccessibleObject<'a>,
    ) -> Option<&'a str> {
        if self.origin_state != Some(accessible_object.id) {
            return None;
        }
        if let Some(item_position) = self.item_position {
            accessible_object.index_in_parent = Some(item_position.number() - 1);
            accessible_object.size_of_group = Some(item_position.total());
        }
        if without_text(accessible_object.object_name)
            && let Some(spoken_text) = self.object_name.spoken_text()
        {
            accessible_object.object_name = Some(spoken_text);
        }
        if without_text(accessible_object.details)
            && let Some(spoken_text) = self
                .details
                .spoken_text()
                .filter(|spoken_text| Some(*spoken_text) != accessible_object.object_name)
        {
            accessible_object.details = Some(spoken_text);
        }
        if !accessible_object.states.includes(State::InputInvalidates) {
            return None;
        }
        self.error.spoken_text().filter(|spoken_text| {
            Some(*spoken_text) != accessible_object.object_name
                && Some(*spoken_text) != accessible_object.details
        })
    }
}

fn destinations_in_focus<'a>(
    relations: impl Iterator<Item = Relation<'a>>,
    accessible_object: AccessibleObject<'_>,
    bus: &str,
    file_path: &str,
    only_error: bool,
) -> SourcesSpoken<Destination> {
    let source_items = sources_spoken_iter(relations.filter_map(|relation| {
        if relation.bus == bus && relation.file_path == file_path {
            return None;
        }
        relation
            .type_known()
            .map(|value_type| (value_type, relation))
    }));
    SourcesSpoken {
        object_name: source_items
            .object_name
            .filter(|_| !only_error && without_text(accessible_object.object_name))
            .and_then(destination),
        details: source_items
            .details
            .filter(|_| !only_error && without_text(accessible_object.details))
            .and_then(destination),
        message_error: source_items
            .message_error
            .filter(|_| !only_error || accessible_object.states.includes(State::InputInvalidates))
            .and_then(destination),
    }
}

fn without_text(spoken_text: Option<&str>) -> bool {
    spoken_text.is_none_or(|spoken_text| spoken_text.trim().is_empty())
}
