//! The parent that an object declares, which may not be the one that holds it.

use accessible_mirror::attributes::Relation;
use domain::{ObjectAddress, ReferenceObject, Relation as TypeRelation};

/// Takes the parent only if the set contains a single destination.
#[must_use]
pub fn parent_unique<'a>(relations: impl Iterator<Item = Relation<'a>>) -> Option<ObjectAddress> {
    let mut parent_objects =
        relations.filter(|relation| relation.type_known() == Some(TypeRelation::ChildLogicalOf));
    let parent_node = parent_objects.next()?;
    if parent_node.bus.is_empty()
        || parent_node.path == "/org/a11y/atspi/null"
        || parent_objects.next().is_some()
    {
        return None;
    }
    ObjectAddress::from_reference(ReferenceObject {
        sender: parent_node.bus,
        path: parent_node.path,
    })
}

/// A root must publish a valid child and no parent relation.
#[must_use]
pub fn is_root<'a>(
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
                path: r.path,
            };
            child != origin_state
                && !r.bus.is_empty()
                && r.path != "/org/a11y/atspi/null"
                && ObjectAddress::from_reference(child).is_some()
        })
}
