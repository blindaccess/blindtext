//! Resolves the logical parents after the first announcement, with a single request in flight.

use domain::{ObjectAddress, Relation as TypeRelation, TextFixed, level_tree_logical};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::attributes::Relation;
use infrastructure_atspi::service::{RequestParentLogical, ServiceMirror, StateParentLogical};

use super::CAPACITY_REFERENCE;

/// One focus and up to fifteen ancestors. A longer chain is left without a level.
const MAXIMUM_NODES: usize = 16;

pub(super) struct LevelLogical {
    request: RequestParentLogical,
    string: [Option<ObjectAddress>; MAXIMUM_NODES],
    quantity: usize,
    pending: bool,
    tier: Option<usize>,
}

impl LevelLogical {
    pub(super) fn new() -> Self {
        Self {
            request: RequestParentLogical::new(),
            string: [None; MAXIMUM_NODES],
            quantity: 0,
            pending: false,
            tier: None,
        }
    }

    pub(super) fn clean_up(&mut self) {
        self.quantity = 0;
        self.tier = None;
    }

    pub(super) fn launch(
        &mut self,
        service: &mut ServiceMirror,
        origin_state: ReferenceObject<'_>,
        parent_node: Option<&ObjectAddress>,
    ) {
        let (Some(origin_state), Some(parent_node)) =
            (ObjectAddress::from_reference(origin_state), parent_node)
        else {
            return;
        };
        self.register_entry(&origin_state);
        self.ask_for(service, parent_node);
    }

    pub(super) fn mark_root(&mut self) {
        self.tier = level_tree_logical(0);
    }

    pub(super) fn move_ahead(&mut self, service: &mut ServiceMirror) {
        if !self.pending {
            return;
        }
        let mut bus = TextFixed::<CAPACITY_REFERENCE>::new();
        let mut path = TextFixed::<CAPACITY_REFERENCE>::new();
        let state = service.advance_parent_logical(&mut self.request, &mut bus, &mut path);
        let parent_node = ObjectAddress::from_reference(ReferenceObject {
            sender: bus.as_str(),
            file_path: path.as_str(),
        });
        match state {
            Ok(StateParentLogical::InProgress) => {}
            Ok(StateParentLogical::WithoutParent) => {
                self.pending = false;
                self.tier = self.quantity.checked_sub(1).and_then(level_tree_logical);
            }
            Ok(StateParentLogical::Found) => match parent_node {
                Some(parent_node) => self.ask_for(service, &parent_node),
                None => self.cancel(service),
            },
            Ok(StateParentLogical::Unsuccessful) | Err(_) => self.cancel(service),
        }
    }

    pub(super) fn cancel(&mut self, service: &mut ServiceMirror) {
        if self.pending {
            service.cancel_parent_logical(&mut self.request);
            self.pending = false;
        }
    }

    pub(super) const fn pending(&self) -> bool {
        self.pending
    }

    pub(super) const fn input_value(&self) -> Option<usize> {
        self.tier
    }

    fn ask_for(&mut self, service: &mut ServiceMirror, parent_node: &ObjectAddress) {
        self.pending = self.register_entry(parent_node)
            && service
                .start_parent_logical(&mut self.request, parent_node.as_reference())
                .is_ok();
    }

    fn register_entry(&mut self, destination: &ObjectAddress) -> bool {
        if self.string[..self.quantity]
            .iter()
            .flatten()
            .any(|previous| previous.as_reference() == destination.as_reference())
        {
            return false;
        }
        let Some(place) = self.string.get_mut(self.quantity) else {
            return false;
        };
        *place = Some(*destination);
        self.quantity += 1;
        true
    }
}

/// Take the parent only if the set contains a single destination.
pub(super) fn parent_unique<'a>(
    relations: impl Iterator<Item = Relation<'a>>,
) -> Option<ObjectAddress> {
    let mut parent_objects =
        relations.filter(|relation| relation.type_known() == Some(TypeRelation::ChildLogicalOf));
    let parent_node = parent_objects.next()?;
    if parent_node.bus.is_empty()
        || parent_node.file_path == "/org/a11y/atspi/null"
        || parent_objects.next().is_some()
    {
        return None;
    }
    ObjectAddress::from_reference(ReferenceObject {
        sender: parent_node.bus,
        file_path: parent_node.file_path,
    })
}

/// A root must publish a valid child and no parent relation.
pub(super) fn is_root<'a>(
    relations: impl Iterator<Item = Relation<'a>> + Clone,
    origin_state: ReferenceObject<'_>,
) -> bool {
    if relations
        .clone()
        .any(|r| r.type_known() == Some(TypeRelation::ChildLogicalOf))
    {
        return false;
    }
    relations
        .filter(|r| r.type_known() == Some(TypeRelation::ParentLogicalOf))
        .any(|r| {
            let child = ReferenceObject {
                sender: r.bus,
                file_path: r.file_path,
            };
            child != origin_state
                && !r.bus.is_empty()
                && r.file_path != "/org/a11y/atspi/null"
                && ObjectAddress::from_reference(child).is_some()
        })
}
