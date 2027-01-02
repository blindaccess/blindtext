//! Looks for a known label and confirms its link to the focus.

use crate::applications::AppQueries;
use crate::applications::RequestStream;
use accessible_mirror::navigation_target::{Privacy, privacy_of};
use accessible_mirror::{Mirror, option_flags, sibling_previous};
use application_layer::{
    known_objects::shell::name_of_focus,
    queries::{FlowQueries, Search},
};
use domain::{
    AccessibleObject, DirectionStream, ObjectAddress, ObjectId, ReferenceObject, Role,
    sources_spoken_iter,
};
use messages::language::SessionLanguage;

use super::relations::RelationsSpoken;

pub(super) struct LabelInverse {
    request: RequestStream,
    candidate_option: Option<ObjectAddress>,
    /// The object whose label before it is of another one.
    denied: Option<ObjectId>,
}

impl LabelInverse {
    pub(super) fn new() -> Self {
        Self {
            request: RequestStream::default(),
            candidate_option: None,
            denied: None,
        }
    }

    pub(super) fn launch(
        &mut self,
        service: &mut AppQueries,
        candidate_option: Option<&ObjectAddress>,
    ) {
        let Some(candidate_option) = candidate_option else {
            return;
        };
        if service
            .start_stream(
                &mut self.request,
                candidate_option.as_reference(),
                DirectionStream::Forward,
            )
            .is_ok()
        {
            self.candidate_option = Some(*candidate_option);
        }
    }

    pub(super) fn move_ahead(
        &mut self,
        service: &mut AppQueries,
        origin_state: Option<ObjectId>,
    ) -> Option<ObjectAddress> {
        self.candidate_option.as_ref()?;
        let source_copied = origin_state
            .and_then(|origin_state| reference(service.mirror(), origin_state))
            .and_then(ObjectAddress::from_reference);
        let response = source_copied.as_ref().map(|origin_state| {
            service.confirm_label_of(&mut self.request, origin_state.as_reference())
        });
        match response {
            Some(Ok(Search::Pending)) => None,
            Some(Ok(Search::Found)) => {
                let candidate_option = self.candidate_option.take()?;
                let label_now = origin_state.and_then(|id| label_previous(service.mirror(), id));
                (label_now.as_ref() == Some(&candidate_option)).then_some(candidate_option)
            }
            Some(Ok(Search::Nothing)) => {
                self.denied = origin_state;
                self.cancel(service);
                None
            }
            _ => {
                self.cancel(service);
                None
            }
        }
    }

    pub(super) fn cancel(&mut self, service: &mut AppQueries) {
        if self.candidate_option.take().is_some() {
            service.cancel_stream(&mut self.request);
        }
    }

    // Tell whether the label before this object said that it is of another one.
    pub(super) fn denies(&self, id: ObjectId) -> bool {
        self.denied == Some(id)
    }

    pub(super) const fn pending(&self) -> bool {
        self.candidate_option.is_some()
    }
}

fn reference(mirror: &Mirror, id: ObjectId) -> Option<ReferenceObject<'_>> {
    let (sender, path) = mirror.reference(id)?;
    Some(ReferenceObject { sender, path })
}

pub(super) fn label_previous(mirror: &Mirror, id: ObjectId) -> Option<ObjectAddress> {
    let accessible_label = sibling_previous(mirror, id)?;
    let view = mirror.accessible_object(accessible_label)?;
    if view.role != Role::Caption || view.obsolete(option_flags::OBSOLETE_ROLE) {
        return None;
    }
    ObjectAddress::from_reference(reference(mirror, accessible_label)?)
}

/// the name that «where am I» says: the object's, or, if it has none, its labels'.
pub(super) fn spoken_name<'a>(
    (mirror, relations): (&'a Mirror, &'a RelationsSpoken),
    panel: Option<ObjectId>,
    accessible_object: &AccessibleObject<'a>,
    language: SessionLanguage,
) -> Option<&'a str> {
    name_of_focus(panel, accessible_object, language)
        .or_else(|| relations.row_of(accessible_object.id))
        // the label may have another name since it was copied with the focus
        .or_else(|| related_label(mirror, accessible_object.id))
        .or_else(|| relations.name_of(accessible_object.id))
        .or_else(|| {
            let is_foreign = relations.denies_label(accessible_object.id);
            label_in_mirror(mirror, accessible_object.id, is_foreign)
        })
}

// The name that an object of the mirror lends to another one.
fn named<'m>(mirror: &'m Mirror, bus: &str, path: &str) -> Option<&'m str> {
    mirror
        .id_of(bus, path)
        // what is around the label counts too: it may be inside a password
        .filter(|label| privacy_of(mirror, *label) == Privacy::Public)
        .and_then(|label| mirror.accessible_object(label))
        .and_then(|view| view.lent_name())
        .filter(|name| !name.trim().is_empty())
}

// The object that the `LabelledBy` relation gives as the label, if it is known now.
fn labelled_by(mirror: &Mirror, id: ObjectId) -> Option<(&str, &str)> {
    let has_old_relations = mirror
        .accessible_object(id)
        .is_some_and(|view| view.obsolete(option_flags::OBSOLETE_RELATIONS));
    let relations = mirror.relations(id).filter(|_| !has_old_relations);
    let related = relations.and_then(|relations| {
        sources_spoken_iter(
            relations.filter_map(|relation| relation.type_known().map(|kind| (kind, relation))),
        )
        .object_name
    });
    related.map(|relation| (relation.bus, relation.path))
}

// The name of that label, as the mirror has it now.
fn related_label(mirror: &Mirror, id: ObjectId) -> Option<&str> {
    let (bus, path) = labelled_by(mirror, id)?;
    named(mirror, bus, path)
}

/// the name of the label that precedes the object, unless it is of another one or a relation gives it.
fn label_in_mirror(mirror: &Mirror, id: ObjectId, is_foreign: bool) -> Option<&str> {
    if is_foreign || labelled_by(mirror, id).is_some() {
        return None;
    }
    let label = label_previous(mirror, id)?;
    named(
        mirror,
        label.as_reference().sender,
        label.as_reference().path,
    )
}

#[cfg(test)]
mod tests {
    use accessible_mirror::{interfaces::Interfaces, test_objects::mirror_with};
    use domain::StateSet;

    use super::*;

    const SENDER: &str = ":1.7";

    // Add an object with its parent.
    fn add(mirror: &mut Mirror, path: &str, name: &str, role: Role, parent: &str) {
        let mut object = mirror.edit(SENDER, path).unwrap();
        object.index_card(name, "", 0, Some((SENDER, parent)));
        object.role(role.number());
        object.states(StateSet::default());
        object.interfaces(Interfaces::default());
    }

    // A label inside a password is as secret as the password, whatever its own role is.
    #[test]
    fn a_label_inside_a_password_lends_no_name() {
        for (around, lent) in [(Role::Panel, Some("Clave")), (Role::FieldOfPassword, None)] {
            let mut mirror = mirror_with(SENDER, "/window", "", Role::Panel);
            add(&mut mirror, "/around", "", around, "/window");
            add(&mut mirror, "/label", "Clave", Role::Caption, "/around");
            assert_eq!(named(&mirror, SENDER, "/label"), lent, "{around:?}");
        }
    }
}
