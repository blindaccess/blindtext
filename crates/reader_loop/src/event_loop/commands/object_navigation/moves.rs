//! Where each move of the navigator goes, as far as the mirror knows.

use accessible_mirror::{Mirror, ViewObject, option_flags, sibling_next, sibling_previous};
use application_layer::known_objects::ancestry::{first_child, sibling_anchor, unwrapped_parent};
use domain::{ObjectId, ReaderCommand};

#[derive(Clone, Copy)]
pub(in super::super) enum ObjectMove {
    Current,
    Parent,
    FirstChild,
    Previous,
    Next,
}

#[derive(Clone, Copy)]
pub(super) enum DestinationQuery {
    Known(ObjectId),
    Indexed { parent: ObjectId, index: i32 },
}

impl ObjectMove {
    // Selects the tree relation that corresponds to each shortcut.
    pub(in super::super) fn from_command(command: ReaderCommand) -> Option<Self> {
        Some(match command {
            ReaderCommand::ReadTheObjectCurrent => Self::Current,
            ReaderCommand::RaiseToTheParent => Self::Parent,
            ReaderCommand::LowerToTheFirstChild => Self::FirstChild,
            ReaderCommand::SiblingPrevious => Self::Previous,
            ReaderCommand::SiblingNext => Self::Next,
            _ => return None,
        })
    }

    // Returns the destination if its relation and position are still current.
    pub(super) fn destination(self, mirror: &Mirror, current: ViewObject<'_>) -> Option<ObjectId> {
        match self {
            Self::Current => Some(current.id),
            Self::Parent => unwrapped_parent(mirror, current),
            Self::FirstChild => first_child(mirror, current),
            Self::Previous => sibling_previous(mirror, sibling_anchor(mirror, current).id),
            Self::Next => sibling_next(mirror, sibling_anchor(mirror, current).id),
        }
    }

    // Determines which data is missing without requesting whole child lists.
    pub(super) fn query(
        self,
        mirror: &Mirror,
        current: ViewObject<'_>,
    ) -> Option<DestinationQuery> {
        let object = current.as_domain();
        match self {
            Self::Current => None,
            Self::Parent => unwrapped_parent(mirror, current).map(DestinationQuery::Known),
            Self::FirstChild => indexed_query(mirror, object.id, 0),
            Self::Previous | Self::Next => {
                let object = sibling_anchor(mirror, current).as_domain();
                let parent = object.parent_node?;
                let original = i32::try_from(object.index_in_parent?).ok()?;
                let difference = if matches!(self, Self::Previous) {
                    -1
                } else {
                    1
                };
                indexed_query(mirror, parent, original.checked_add(difference)?)
            }
        }
    }
}

// Limits the request to a possible index of the parent.
fn indexed_query(mirror: &Mirror, parent: ObjectId, index: i32) -> Option<DestinationQuery> {
    let unsigned_index = u32::try_from(index).ok()?;
    let view = mirror.accessible_object(parent)?;
    let children = view
        .amount_children
        .filter(|_| !view.obsolete(option_flags::OBSOLETE_CHILDREN));
    if !mirror.can_query_children(parent) || children.is_some_and(|count| unsigned_index >= count) {
        return None;
    }
    Some(DestinationQuery::Indexed { parent, index })
}
