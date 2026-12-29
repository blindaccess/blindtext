//! pure structure rules by relationships (`f17.050`, `f17.052` and `f17.053`).
//!
//! computes the position in group through `MemberOf` (`f17.050`), reusing [`GroupPosition`]
//! (`f05.021`), and the level in the logical tree through `ChildLogicalOf` (`f17.052`, inverse of
//! `ParentLogicalOf` `f17.053`), reusing [`level_tree_logical`] (`f05.022`), without reserving
//! memory.

use crate::{GroupPosition, level_tree_logical};

/// Parents that a tree can have over an object before the count stops.
const CAPACITY_PARENTS: usize = 128;

/// fixed stack register to detect cycles without reserving memory.
struct RecordVisited<I, const N: usize = CAPACITY_PARENTS> {
    starting: I,
    visited_items: [Option<I>; N],
    quantity: usize,
}

impl<I: Copy + Eq, const N: usize> RecordVisited<I, N> {
    const fn new(starting: I) -> Self {
        Self {
            starting,
            visited_items: [None; N],
            quantity: 0,
        }
    }

    const fn limit_effective(limit: usize) -> usize {
        if limit < N { limit } else { N }
    }

    const fn quantity(&self) -> usize {
        self.quantity
    }

    fn includes(&self, candidate: I) -> bool {
        if candidate == self.starting {
            return true;
        }
        self.visited_items
            .iter()
            .take(self.quantity)
            .any(|&visited| visited == Some(candidate))
    }

    fn register_entry(&mut self, accessible_object: I) {
        if let Some(space) = self.visited_items.get_mut(self.quantity) {
            *space = Some(accessible_object);
            self.quantity += 1;
        }
    }
}

/// computes the one-based position and the total of `accessible_object` within `participants` (`f17.050` and
/// `f05.021`).
///
/// Respects the order received. If a member appears repeated, it counts it only once, at its first
/// appearance, to avoid distorting the total or the position. Returns `None` if the list is empty
/// or if `accessible_object` does not belong to it.
#[must_use]
pub fn position_per_members<I: Copy + Eq>(
    accessible_object: I,
    participants: &[I],
) -> Option<GroupPosition> {
    let mut index_object = None;
    let mut total_unique = 0usize;

    for (item_index, &member) in participants.iter().enumerate() {
        let already_counted = participants
            .iter()
            .take(item_index)
            .any(|&prior_state| prior_state == member);
        if already_counted {
            continue;
        }
        if member == accessible_object {
            index_object = Some(total_unique);
        }
        total_unique += 1;
    }

    let item_index = u32::try_from(index_object?).ok()?;
    let total = u32::try_from(total_unique).ok()?;
    GroupPosition::from_index(item_index, total)
}

/// result of computing the level in a logical tree through parents (`f17.052`, `f17.053` and
/// `f05.022`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelTree {
    /// one-based level (`1` for the root).
    Level(usize),
    /// the hop limit was reached before arriving at the root.
    LimitReached,
    /// a cycle was detected in the chain of logical parents.
    Cycle,
}

/// computes the one-based level of `accessible_object` by climbing through its logical parent (`f17.052`,
/// `f17.053` and `f05.022`).
///
/// `search_parent` returns the logical parent of each object (`ChildLogicalOf`, inverse of
/// `ParentLogicalOf`). It bounds the traversal to the minimum between `limit` and [`CAPACITY_PARENTS`]
/// without reserving memory, and stops at cycles or on reaching the limit.
#[must_use]
pub fn level_per_parents<I: Copy + Eq>(
    accessible_object: I,
    limit: usize,
    mut search_parent: impl FnMut(I) -> Option<I>,
) -> LevelTree {
    let limit_effective = RecordVisited::<I>::limit_effective(limit);
    let mut registration = RecordVisited::<I>::new(accessible_object);
    let mut current_item = accessible_object;

    loop {
        let Some(parent_node) = search_parent(current_item) else {
            return match level_tree_logical(registration.quantity()) {
                Some(tier) => LevelTree::Level(tier),
                None => LevelTree::LimitReached,
            };
        };
        if registration.includes(parent_node) {
            return LevelTree::Cycle;
        }
        // The limit is checked only when there is another parent: a root reached exactly at the
        // limit still gives its level.
        if registration.quantity() >= limit_effective {
            return LevelTree::LimitReached;
        }
        registration.register_entry(parent_node);
        current_item = parent_node;
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod test_suite {
    use super::CAPACITY_PARENTS;
    use super::{LevelTree, level_per_parents, position_per_members};
    use crate::{GroupPosition, ObjectId};

    fn id(input_value: u32) -> ObjectId {
        ObjectId::new(input_value).expect("identificador distinto de cero")
    }

    #[test]
    fn member_positions_work_in_groups_of_two_and_five() {
        let group_two = [id(10), id(20)];
        assert_eq!(
            position_per_members(id(20), &group_two),
            GroupPosition::from_index(1, 2)
        );

        let group_five = [id(1), id(2), id(3), id(4), id(5)];
        assert_eq!(
            position_per_members(id(2), &group_five),
            GroupPosition::from_index(1, 5)
        );
    }

    #[test]
    fn member_position_returns_none_when_missing_or_empty() {
        let empties: [ObjectId; 0] = [];
        assert_eq!(position_per_members(id(1), &empties), None);
        assert_eq!(position_per_members(id(9), &[id(1), id(2)]), None);
    }

    #[test]
    fn member_positions_count_duplicates_once() {
        let with_repeated = [id(1), id(2), id(1), id(3), id(2)];
        assert_eq!(
            position_per_members(id(1), &with_repeated),
            GroupPosition::from_index(0, 3)
        );
        assert_eq!(
            position_per_members(id(3), &with_repeated),
            GroupPosition::from_index(2, 3)
        );
    }

    #[test]
    fn parent_depth_works_for_trees_of_one_to_three_levels() {
        let look_up = |current_item: ObjectId| match current_item.input_value() {
            3 => Some(id(2)),
            2 => Some(id(1)),
            _ => None,
        };

        assert_eq!(level_per_parents(id(1), 10, look_up), LevelTree::Level(1));
        assert_eq!(level_per_parents(id(2), 10, look_up), LevelTree::Level(2));
        assert_eq!(level_per_parents(id(3), 10, look_up), LevelTree::Level(3));
        assert_eq!(level_per_parents(id(1), 0, look_up), LevelTree::Level(1));
        assert_eq!(level_per_parents(id(3), 2, look_up), LevelTree::Level(3));
        assert_eq!(
            level_per_parents(id(3), 1, look_up),
            LevelTree::LimitReached
        );
    }

    #[test]
    fn parent_depth_detects_cycle_without_looping() {
        let cycle_own = |current_item: ObjectId| Some(current_item);
        assert_eq!(level_per_parents(id(1), 10, cycle_own), LevelTree::Cycle);

        let cycle_indirect = |current_item: ObjectId| {
            Some(match current_item.input_value() {
                2 => id(3),
                _ => id(2),
            })
        };
        assert_eq!(
            level_per_parents(id(1), 10, cycle_indirect),
            LevelTree::Cycle
        );
    }

    #[test]
    fn parent_depth_stops_at_configured_limit() {
        let string = |current_item: ObjectId| Some(id(current_item.input_value() + 1));
        assert_eq!(level_per_parents(id(1), 0, string), LevelTree::LimitReached);
        assert_eq!(level_per_parents(id(1), 2, string), LevelTree::LimitReached);
        assert_eq!(
            level_per_parents(id(1), CAPACITY_PARENTS + 5, string),
            LevelTree::LimitReached
        );
    }
}
