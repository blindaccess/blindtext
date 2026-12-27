//! Reads the position declared by a virtual web collection.

use domain::{GroupPosition, Role};
use infrastructure_atspi::{
    mirror::{Mirror, ViewObject, table::option_flags},
    navigation_target::web_document,
};

// Prefers the declared member and total over the index of the materialized children.
pub(super) fn position_of_web_item(
    mirror: &Mirror,
    view: &ViewObject<'_>,
) -> Option<GroupPosition> {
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
