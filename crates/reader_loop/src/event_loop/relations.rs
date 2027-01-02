//! Sources of second-part text, with a fixed request per source.

mod patience;
mod plan;
mod row_name;
mod source_state;
mod table_row;
mod typo;

use std::time::{Duration, Instant};

use crate::applications::AppQueries;
use accessible_mirror::attributes::Relation;
use domain::{
    AccessibleObject, GroupPosition, ObjectAddress, ObjectId, ReferenceObject, SourcesSpoken,
    State, TextFixed, sources_spoken_iter,
};
use messages::language::SessionLanguage;
use messages::speak_focus::MAXIMUM_BYTES_NAME;

use super::inverse_label::LabelInverse;
use super::logical_level::LevelLogical;
use application_layer::known_objects::web_metadata::window_without_word;
use patience::Patience;
use plan::RelationPlan;
use row_name::RowName;
use row_name::is_unnamed_row;
use source_state::SourceState;
use table_row::row_cell;
use typo::Typo;

const TIMEOUT_RELATIONS: Duration = Duration::from_millis(50);

/// A bit more than what is said of a name, so that whoever says it knows that it was cut.
type TextContent = TextFixed<{ MAXIMUM_BYTES_NAME + 56 }>;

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
    /// How long the label is waited for: without it only the role is heard.
    label_time: Patience,
}

fn destination(relation: Relation<'_>) -> Option<ObjectAddress> {
    ObjectAddress::from_reference(ReferenceObject {
        sender: relation.bus,
        path: relation.path,
    })
}

impl RelationsSpoken {
    pub(super) fn new() -> Self {
        Self {
            origin_state: None,
            deadline: None,
            object_name: SourceState::new(),
            details: SourceState::new(),
            error: SourceState::new(),
            item_position: None,
            tier: LevelLogical::new(),
            inverse_label: LabelInverse::new(),
            row_name: RowName::new(),
            typo: Typo::new(),
            label_time: Patience::start(Instant::now()),
        }
    }

    pub(super) fn clean_up(&mut self) {
        self.origin_state = None;
        self.deadline = None;
        self.object_name.text.clear();
        self.row_name.clear();
        self.details.text.clear();
        self.error.text.clear();
        self.item_position = None;
        self.tier.clean_up();
        self.typo.clear();
    }

    // Collects destinations from the mirror and starts the queries still needed.
    pub(super) fn launch(
        &mut self,
        service: &mut AppQueries,
        bus: &str,
        path: &str,
        only_error: bool,
    ) {
        let mirror = service.mirror();
        let Some(view) = mirror
            .id_of(bus, path)
            .and_then(|id| mirror.accessible_object(id))
        else {
            return;
        };
        let reference = ReferenceObject { sender: bus, path };
        let window = (!only_error)
            .then(|| window_without_word(mirror, view.id))
            .flatten();
        let row_cell = (!only_error)
            .then(|| row_cell(service, bus, &view))
            .flatten();
        let object = view.id;
        let plan = self.plan_relations(mirror, view, reference, only_error);
        if let Some(mut plan) = plan {
            plan.row_cell = row_cell;
            self.launch_plan(service, reference, &plan);
        } else if let Some(place) = &row_cell {
            // the row does not need the relations, which may never come
            self.origin_state = Some(object);
            self.row_name.launch_cell(service, place);
        }
        if let Some(window) = window {
            self.typo.launch(service, &window);
        }
        self.label_time = Patience::start(Instant::now());
        self.deadline = (!self.finished_operations()).then(|| Instant::now() + TIMEOUT_RELATIONS);
    }

    // Ask for the text of each source of the focus.
    fn launch_plan(
        &mut self,
        service: &mut AppQueries,
        reference: ReferenceObject<'_>,
        plan: &RelationPlan,
    ) {
        self.object_name
            .launch(service, plan.destinations.object_name.as_ref());
        self.inverse_label
            .launch(service, plan.accessible_label.as_ref());
        if let Some(place) = &plan.row_cell {
            self.row_name.launch_cell(service, place);
        } else if plan.unnamed_row {
            self.row_name.launch(service, reference);
        }
        self.details
            .launch(service, plan.destinations.details.as_ref());
        self.error
            .launch(service, plan.destinations.message_error.as_ref());
        self.tier.launch(service, reference, plan.parent.as_ref());
    }

    pub(super) fn move_ahead(&mut self, service: &mut AppQueries) -> bool {
        self.object_name.move_ahead(service);
        self.details.move_ahead(service);
        self.error.move_ahead(service);
        self.typo.move_ahead(service);
        self.row_name.move_ahead(service);
        // an answer that has already come counts, however late the reader looks at it
        self.tier.move_ahead(service);
        if let Some(accessible_label) = self.inverse_label.move_ahead(service, self.origin_state) {
            self.label_time.renew(Instant::now());
            self.object_name.launch(service, Some(&accessible_label));
            self.object_name.move_ahead(service);
        }
        let now = Instant::now();
        if self.deadline.is_some_and(|deadline| now >= deadline) {
            self.leave_late_answers(service, now);
        }
        if self.finished_operations() {
            self.deadline = None;
            return true;
        }
        false
    }

    // Stop waiting for what took too long. Only a name tells a control from the ones beside it, so it
    // has more time than the rest.
    fn leave_late_answers(&mut self, service: &mut AppQueries, now: Instant) {
        self.cancel_details(service);
        let is_label_asked = self.object_name.pending || self.inverse_label.pending();
        let label = is_label_asked.then(|| self.label_time.deadline());
        if label.is_some_and(|until| now >= until) {
            self.cancel_label(service);
        }
        let row = self.row_name.deadline();
        if row.is_some_and(|until| now >= until) {
            self.row_name.cancel(service);
        }
        let remaining = [label, row].into_iter().flatten();
        self.deadline = remaining.filter(|until| now < *until).min();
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

    pub(super) fn cancel(&mut self, service: &mut AppQueries) {
        self.cancel_details(service);
        self.cancel_label(service);
        self.row_name.cancel(service);
    }

    // Stop asking for the label.
    fn cancel_label(&mut self, service: &mut AppQueries) {
        self.object_name.cancel(service);
        self.inverse_label.cancel(service);
    }

    // Stop asking everything but the name.
    fn cancel_details(&mut self, service: &mut AppQueries) {
        self.details.cancel(service);
        self.error.cancel(service);
        self.tier.cancel(service);
        self.typo.cancel(service);
    }

    pub(super) fn tier(&self, accessible_object: ObjectId) -> Option<usize> {
        self.tier
            .value()
            .filter(|_| self.origin_state == Some(accessible_object))
    }

    // Leave what came from objects that may be private by now, right before it is said.
    pub(super) fn leave_private(&mut self, service: &AppQueries, language: SessionLanguage) {
        self.object_name.leave_private(service, language);
        self.row_name.leave_private(service, language);
        self.details.leave_private(service, language);
        self.error.leave_private(service, language);
        self.typo.leave_private(service);
    }

    // The same, and tell whether something had to be left.
    pub(super) fn loses_private(
        &mut self,
        service: &AppQueries,
        language: SessionLanguage,
    ) -> bool {
        let before = self.text_lengths();
        self.leave_private(service, language);
        self.text_lengths() != before
    }

    // How long is each text that came from another object.
    fn text_lengths(&self) -> [usize; 5] {
        [
            self.object_name.text(),
            self.row_name.text(),
            self.details.text(),
            self.error.text(),
            self.typo.word(),
        ]
        .map(|text| text.map_or(0, str::len))
    }

    // The word of a spelling window, if it had to be asked for.
    pub(super) fn typo(&self) -> Option<&str> {
        self.typo.word()
    }

    // Return the name that the relations gave to this object.
    pub(super) fn name_of(&self, accessible_object: ObjectId) -> Option<&str> {
        let label = || self.object_name.text();
        let name = self.row_name.text().or_else(label);
        name.filter(|_| self.origin_state == Some(accessible_object))
    }

    // The text of the row of this object, which goes before any label.
    pub(super) fn row_of(&self, accessible_object: ObjectId) -> Option<&str> {
        let row = self.row_name.text();
        row.filter(|_| self.origin_state == Some(accessible_object))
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
        // the text of a row takes the place of the name of its cell, and a label only fills a gap
        let label = self.object_name.text();
        let label = label.filter(|_| without_text(accessible_object.object_name));
        if let Some(name) = self.row_name.text().or(label) {
            accessible_object.object_name = Some(name);
        }
        if without_text(accessible_object.details)
            && let Some(text) = self
                .details
                .text()
                .filter(|text| Some(*text) != accessible_object.object_name)
        {
            accessible_object.details = Some(text);
        }
        if !accessible_object.states.includes(State::InputInvalidates) {
            return None;
        }
        self.error.text().filter(|text| {
            Some(*text) != accessible_object.object_name && Some(*text) != accessible_object.details
        })
    }
}

// Tell whether an object is told by the content of its row, which has to be asked.
pub(super) fn tells_its_row(
    service: &AppQueries,
    bus: &str,
    object: &AccessibleObject<'_>,
) -> bool {
    let view = || service.mirror().accessible_object(object.id);
    is_unnamed_row(object) || view().is_some_and(|view| row_cell(service, bus, &view).is_some())
}

fn destinations_in_focus<'a>(
    relations: impl Iterator<Item = Relation<'a>>,
    accessible_object: AccessibleObject<'_>,
    bus: &str,
    path: &str,
    only_error: bool,
) -> SourcesSpoken<ObjectAddress> {
    let source_items = sources_spoken_iter(relations.filter_map(|relation| {
        if relation.bus == bus && relation.path == path {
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

fn without_text(text: Option<&str>) -> bool {
    text.is_none_or(|text| text.trim().is_empty())
}
