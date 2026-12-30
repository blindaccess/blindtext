//! Prepares the destinations of the focus's relations.

use accessible_mirror::{Mirror, ViewObject, attributes::Relations, option_flags};
use domain::{ObjectAddress, ReferenceObject, SourcesSpoken};

use super::super::inverse_label::label_previous;
use super::{
    RelationsSpoken, destinations_in_focus, is_unnamed_row, table_row::RowCell, without_text,
};
use application_layer::known_objects::{
    group_position::{position_of_option, position_of_web_item},
    logical_parent::{is_root, parent_unique},
};

// Gathers the confirmed destinations before sending the requests.
pub(super) struct RelationPlan {
    pub(super) destinations: SourcesSpoken<ObjectAddress>,
    pub(super) accessible_label: Option<ObjectAddress>,
    pub(super) parent: Option<ObjectAddress>,
    pub(super) unnamed_row: bool,
    /// The focus is a cell of a list, which is told by its whole row.
    pub(super) row_cell: Option<RowCell>,
}

impl RelationsSpoken {
    // Uses the group attributes and prepares the relations of the current focus.
    pub(super) fn plan_relations(
        &mut self,
        mirror: &Mirror,
        view: ViewObject<'_>,
        reference: ReferenceObject<'_>,
        only_error: bool,
    ) -> Option<RelationPlan> {
        if view.defunct() {
            return None;
        }
        if !only_error {
            self.item_position = position_of_web_item(mirror, &view);
            self.origin_state = self.item_position.map(|_| view.id);
        }
        if view.obsolete(option_flags::OBSOLETE_RELATIONS) {
            return None;
        }
        let relations = mirror.relations(view.id)?;
        self.origin_state = Some(view.id);
        let accessible_object = view.as_domain();
        let parent = (!only_error)
            .then(|| self.plan_membership(mirror, &view, relations.clone(), reference))
            .flatten();
        let destinations = destinations_in_focus(
            relations,
            accessible_object,
            reference.sender,
            reference.path,
            only_error,
        );
        let unnamed = !only_error
            && destinations.object_name.is_none()
            && without_text(accessible_object.object_name);
        let unnamed_row = unnamed && is_unnamed_row(&accessible_object);
        let accessible_label = (unnamed && !unnamed_row)
            .then(|| label_previous(mirror, view.id))
            .flatten();
        Some(RelationPlan {
            destinations,
            accessible_label,
            parent,
            unnamed_row,
            row_cell: None,
        })
    }

    // Keeps the logical parent and the position of the native options.
    fn plan_membership(
        &mut self,
        mirror: &Mirror,
        view: &ViewObject<'_>,
        relations: Relations<'_>,
        reference: ReferenceObject<'_>,
    ) -> Option<ObjectAddress> {
        if self.item_position.is_none() {
            self.item_position = position_of_option(mirror, view, relations.clone());
        }
        if is_root(relations.clone(), reference) {
            self.tier.mark_root();
        }
        parent_unique(relations)
    }
}
