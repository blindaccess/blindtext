//! The position of an object in its group, as the application declares it.

use accessible_mirror::{
    Mirror, ViewObject, attributes::Relation, navigation_target::web_document, option_flags,
};
use domain::{GroupPosition, ObjectId, Role, position_per_members};

/// Reads the position of a native option from its group relations.
pub fn position_of_option<'a>(
    mirror: &Mirror,
    view: &ViewObject<'_>,
    relations: impl Iterator<Item = Relation<'a>>,
) -> Option<GroupPosition> {
    if view.role != Role::ButtonOfOption || view.obsolete(option_flags::OBSOLETE_ROLE) {
        return None;
    }
    position_related(view.id, relations, |relation| {
        let id = mirror.id_of(relation.bus, relation.path)?;
        let member = mirror.accessible_object(id)?;
        (!member.defunct()
            && !member.obsolete(option_flags::OBSOLETE_ROLE)
            && member.role == Role::ButtonOfOption)
            .then_some(id)
    })
}

/// Reads the position of an object of a web page. The declared member and total go before the index of the
/// children that the page has made.
#[must_use]
pub fn position_of_web_item(mirror: &Mirror, view: &ViewObject<'_>) -> Option<GroupPosition> {
    if !matches!(
        view.role,
        Role::ElementOfList
            | Role::ElementOfMenu
            | Role::Tab
            | Role::ElementOfTree
            | Role::ButtonOfOption
    ) || view.obsolete(option_flags::OBSOLETE_ROLE | option_flags::OBSOLETE_ATTRIBUTES)
    {
        return None;
    }
    web_document(mirror, view.id)?;
    let attributes = mirror.attributes(view.id)?;
    let number = attributes.retrieve_value("posinset")?.parse::<u32>().ok()?;
    let total = attributes.retrieve_value("setsize")?.parse::<u32>().ok()?;
    GroupPosition::from_index(number.checked_sub(1)?, total)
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
        ObjectId::new(number).unwrap()
    }

    fn relation(path: &str) -> Relation<'_> {
        Relation {
            value_type: domain::Relation::MemberOf.number(),
            bus: ":1.1",
            path,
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
        let outcome = position_related(id(2), listing.into_iter(), |r| match r.path {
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
            position_related(id(1), listing.into_iter(), |r| (r.path == "/a")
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
