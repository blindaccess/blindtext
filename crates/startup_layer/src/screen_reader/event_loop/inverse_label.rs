//! Looks for a known label and confirms its link to the focus.

use domain::{AccessibleObject, DirectionStream, ObjectId, Role, sources_spoken_iter};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::{Mirror, sibling_previous, table::option_flags};
use infrastructure_atspi::service::{RequestStream, ServiceMirror, StateStream};
use messages::language::SessionLanguage;

use super::relations::Destination;

pub(super) struct LabelInverse {
    request: RequestStream,
    candidate_option: Option<Destination>,
}

impl LabelInverse {
    pub(super) fn new_instance() -> Self {
        Self {
            request: RequestStream::new_item(),
            candidate_option: None,
        }
    }

    pub(super) fn launch(
        &mut self,
        service: &mut ServiceMirror,
        candidate_option: Option<&Destination>,
    ) {
        let Some(candidate_option) = candidate_option else {
            return;
        };
        if service
            .start_stream(
                &mut self.request,
                candidate_option.reference(),
                DirectionStream::Forward,
            )
            .is_ok()
        {
            self.candidate_option = Some(*candidate_option);
        }
    }

    pub(super) fn move_ahead(
        &mut self,
        service: &mut ServiceMirror,
        origin_state: Option<ObjectId>,
    ) -> Option<Destination> {
        self.candidate_option.as_ref()?;
        let source_copied = origin_state
            .and_then(|origin_state| reference(service.mirror(), origin_state))
            .and_then(Destination::desde);
        let response = source_copied.as_ref().map(|origin_state| {
            service.confirm_label_of(&mut self.request, origin_state.reference())
        });
        match response {
            Some(Ok(StateStream::InProgress)) => None,
            Some(Ok(StateStream::Found)) => {
                let candidate_option = self.candidate_option.take()?;
                let current_item = origin_state.and_then(|id| label_previous(service.mirror(), id));
                (current_item.as_ref() == Some(&candidate_option)).then_some(candidate_option)
            }
            _ => {
                self.cancel(service);
                None
            }
        }
    }

    pub(super) fn cancel(&mut self, service: &mut ServiceMirror) {
        if self.candidate_option.take().is_some() {
            service.cancel_stream(&mut self.request);
        }
    }

    pub(super) const fn pending(&self) -> bool {
        self.candidate_option.is_some()
    }
}

fn reference(mirror: &Mirror, id: ObjectId) -> Option<ReferenceObject<'_>> {
    let (sender, file_path) = mirror.reference(id)?;
    Some(ReferenceObject { sender, file_path })
}

pub(super) fn label_previous(mirror: &Mirror, id: ObjectId) -> Option<Destination> {
    let accessible_label = sibling_previous(mirror, id)?;
    let view = mirror.accessible_object(accessible_label)?;
    if view.role != Role::Caption || view.obsolete(option_flags::OBSOLETE_ROLE) {
        return None;
    }
    Destination::desde(reference(mirror, accessible_label)?)
}

/// the name that «where am I» says: the object's, or, if it has none, its labels'.
pub(super) fn spoken_name<'a>(
    mirror: &'a Mirror,
    panel: Option<ObjectId>,
    accessible_object: &AccessibleObject<'a>,
    language: SessionLanguage,
) -> Option<&'a str> {
    super::overview::name_of_focus(panel, accessible_object, language)
        .or_else(|| label_in_mirror(mirror, accessible_object.id))
}

/// the name the object's labels give it, if the mirror knows them: the `LabelledBy` relation or, if
/// there is none, the label that precedes it.
fn label_in_mirror(mirror: &Mirror, id: ObjectId) -> Option<&str> {
    let named = |bus: &str, file_path: &str| {
        mirror
            .id_de(bus, file_path)
            .and_then(|label| mirror.accessible_object(label))
            .filter(|view| !view.defunct())
            .and_then(|view| view.as_domain().object_name)
            .filter(|name| !name.trim().is_empty())
    };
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
    if let Some(relation) = related {
        return named(relation.bus, relation.file_path);
    }
    label_previous(mirror, id).and_then(|label| named(label.bus.as_str(), label.file_path.as_str()))
}
