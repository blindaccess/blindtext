//! Reads the position of a native option from its group relations.

use domain::{GroupPosition, ObjectId, Role, position_per_members};
use infrastructure_atspi::mirror::{Mirror, ViewObject, attributes::Relation, table::option_flags};

pub(super) fn position_of_option<'a>(
    mirror: &Mirror,
    view: &ViewObject<'_>,
    relations: impl Iterator<Item = Relation<'a>>,
) -> Option<GroupPosition> {
    if view.role != Role::ButtonOfOption || view.obsolete(option_flags::OBSOLETE_ROLE) {
        return None;
    }
    position_related(view.id, relations, |relation| {
        let id = mirror.id_de(relation.bus, relation.file_path)?;
        let member = mirror.accessible_object(id)?;
        (!member.defunct()
            && !member.obsolete(option_flags::OBSOLETE_ROLE)
            && member.role == Role::ButtonOfOption)
            .then_some(id)
    })
}

/// Only a complete list of known options is accepted, in the order received.
fn position_related<'a>(
    accessible_object: ObjectId,
    relations: impl Iterator<Item = Relation<'a>>,
    mut resolve_value: impl FnMut(Relation<'a>) -> Option<ObjectId>,
) -> Option<GroupPosition> {
    const MAXIMUM_MEMBERS: usize = 64;
    let mut participants = [None; MAXIMUM_MEMBERS];
    let mut quantity = 0;
    for relation in relations.filter(|r| r.type_known() == Some(domain::Relation::MemberOf)) {
        let member = resolve_value(relation)?;
        *participants.get_mut(quantity)? = Some(member);
        quantity += 1;
    }
    // The pure rule checks that the focus is present and removes duplicates.
    position_per_members(Some(accessible_object), &participants[..quantity])
}

#[cfg(test)]
mod tests_position {
    use super::*;

    fn id(number: u32) -> ObjectId {
        ObjectId::new_item(number).unwrap()
    }

    fn relation(file_path: &str) -> Relation<'_> {
        Relation {
            value_type: domain::Relation::MemberOf.input_value(),
            bus: ":1.1",
            file_path,
        }
    }

    #[test]
    fn preserves_order_and_counts_duplicates_once() {
        let listing = [
            relation("/a"),
            relation("/b"),
            relation("/a"),
            relation("/c"),
        ];
        let outcome = position_related(id(2), listing.into_iter(), |r| match r.file_path {
            "/a" => Some(id(1)),
            "/b" => Some(id(2)),
            "/c" => Some(id(3)),
            _ => None,
        });
        assert_eq!(outcome, GroupPosition::from_index(1, 3));
    }

    #[test]
    fn rejects_unknown_destinations_and_missing_focus() {
        let listing = [relation("/a"), relation("/b")];
        assert_eq!(
            position_related(id(1), listing.into_iter(), |r| (r.file_path == "/a")
                .then_some(id(1))),
            None
        );
        assert_eq!(
            position_related(id(3), listing.into_iter(), |_| Some(id(1))),
            None
        );
    }

    #[test]
    fn rejects_list_larger_than_storage() {
        let listing = [relation("/a"); 65];
        assert_eq!(
            position_related(id(1), listing.into_iter(), |_| Some(id(1))),
            None
        );
    }
}
