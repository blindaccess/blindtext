//! Load a very wide document in groups around the object being read.

use application_layer::queries::PageIndex;
use std::collections::VecDeque;
use std::ops::Range;

use accessible_mirror::{Mirror, navigation_target::HEIGHT_MAXIMUM, page_order::page_order_in};
use domain::{NavigationDirection, ObjectId};

use super::super::window_review::discovery::{CHILDREN_PER_GROUP, wide_root};
use super::{DocumentDiscovery, DocumentIndex, IndexStage};
use crate::service::ServiceMirror;

// Forget the oldest groups before the mirror needs their slots.
const REMEMBERED_GROUPS: usize = 96;

// How many times a group that could not be read is requested.
const MAXIMUM_FAILURES: u8 = 3;

/// Numbers of the groups that were requested in this revision.
#[derive(Default)]
pub(super) struct RequestedGroups {
    known: VecDeque<u32>,
    /// The groups that could not be read to their end, and how many times it happened.
    failed: VecDeque<(u32, u8)>,
}

impl RequestedGroups {
    // Remember a group once and drop the oldest one.
    pub(super) fn note(&mut self, group: u32) {
        self.known.retain(|&known| known != group);
        if self.known.len() == REMEMBERED_GROUPS {
            self.known.pop_front();
        }
        self.known.push_back(group);
    }

    // Leave a gap where a group could not be read, from the child where it stopped.
    pub(super) fn note_failure(&mut self, child: i32) {
        let Ok(child) = u32::try_from(child) else {
            return;
        };
        let group = child / CHILDREN_PER_GROUP;
        self.known.retain(|&known| known != group);
        if let Some((_, times)) = self.failed.iter_mut().find(|(failed, _)| *failed == group) {
            *times = times.saturating_add(1);
            return;
        }
        if self.failed.len() == REMEMBERED_GROUPS {
            self.failed.pop_front();
        }
        self.failed.push_back((group, 1));
    }

    // Ask again for a group without one of its children. After the last time it stays as it is,
    // because the rest of the page is on its other side.
    pub(super) fn note_gap(&mut self, child: i32) {
        let group = u32::try_from(child).unwrap_or_default() / CHILDREN_PER_GROUP;
        let times = self.failed.iter().find(|(failed, _)| *failed == group);
        if times.map_or(0, |(_, times)| *times) + 1 < MAXIMUM_FAILURES {
            self.note_failure(child);
        }
    }

    // Tell whether a group is still worth asking for.
    fn can_be_read(&self, group: u32) -> bool {
        let is_lost = |&(failed, times): &(u32, u8)| failed == group && times >= MAXIMUM_FAILURES;
        !self.failed.iter().any(is_lost)
    }

    // Bound the requested groups that touch each other around this one.
    fn run(&self, group: u32) -> Range<u32> {
        let mut run = group..group.saturating_add(1);
        while run.start > 0 && self.known.contains(&(run.start - 1)) {
            run.start -= 1;
        }
        while self.known.contains(&run.end) {
            run.end += 1;
        }
        run
    }

    // Choose the group of the object, or the one next to its run.
    fn missing(&self, group: u32, side: Option<NavigationDirection>, children: u32) -> Option<u32> {
        let missing = if self.known.contains(&group) {
            let run = self.run(group);
            match side? {
                NavigationDirection::Previous => run.start.checked_sub(1),
                NavigationDirection::Next => {
                    (run.end < children.div_ceil(CHILDREN_PER_GROUP)).then_some(run.end)
                }
            }
        } else {
            Some(group)
        };
        missing.filter(|group| self.can_be_read(*group))
    }
}

// Find the group of the child of the root that contains this object.
fn group_of(mirror: &Mirror, root: ObjectId, object: ObjectId) -> Option<u32> {
    let mut steps = [(0, 0); HEIGHT_MAXIMUM];
    match page_order_in(mirror, object, root, &mut steps)?.first() {
        None => Some(0),
        Some(&(u32::MAX, _)) => None,
        Some(&(index, _)) => Some(index / CHILDREN_PER_GROUP),
    }
}

impl DocumentIndex {
    /// Bound the children of the root that can be read around an object without a gap.
    #[must_use]
    pub(in crate::service) fn readable_children(
        &self,
        mirror: &Mirror,
        object: ObjectId,
    ) -> Option<Range<u32>> {
        if !wide_root(mirror, self.root) {
            return None;
        }
        let run = self.groups.run(group_of(mirror, self.root, object)?);
        let edge = |group: u32| group.saturating_mul(CHILDREN_PER_GROUP);
        Some(edge(run.start)..edge(run.end))
    }
}

impl ServiceMirror {
    /// Request the group of an object, or the one next to its run on that side.
    pub(in crate::service) fn extend_document_index(
        &self,
        index: &mut DocumentIndex,
        object: ObjectId,
        side: Option<NavigationDirection>,
    ) -> bool {
        let mirror = self.mirror();
        if !matches!(index.stage, IndexStage::Partial) || !index.tracks(mirror, index.root) {
            return false;
        }
        let Some(discovery) = next_discovery(mirror, index, object, side) else {
            return false;
        };
        index.stage = IndexStage::Discovering(Box::new(discovery));
        true
    }
}

// Prepare the traversal of the missing group and remember it.
fn next_discovery(
    mirror: &Mirror,
    index: &mut DocumentIndex,
    object: ObjectId,
    side: Option<NavigationDirection>,
) -> Option<DocumentDiscovery> {
    if !wide_root(mirror, index.root) {
        return None;
    }
    let children = mirror.accessible_object(index.root)?.amount_children?;
    let group = group_of(mirror, index.root, object)?;
    let group = index.groups.missing(group, side, children)?;
    let mut discovery = index.start_discovery(mirror)?;
    discovery.first_child = i32::try_from(group * CHILDREN_PER_GROUP).ok()?;
    discovery.partial = true;
    index.groups.note(group);
    Some(discovery)
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // Mark a list of groups as requested.
    fn requested(groups: &[u32]) -> RequestedGroups {
        let mut requested = RequestedGroups::default();
        for &group in groups {
            requested.note(group);
        }
        requested
    }

    // The lines of a far jump must not touch the first lines of the page.
    #[test]
    fn a_run_stops_at_the_first_missing_group() {
        let groups = requested(&[0, 1, 140, 139]);
        assert_eq!(groups.run(1), 0..2);
        assert_eq!(groups.run(140), 139..141);
        assert_eq!(groups.run(70), 70..71);
    }

    // Reading in either direction asks for the neighbour, never past the page.
    #[test]
    fn asks_for_the_own_group_and_then_its_neighbours() {
        let groups = requested(&[0, 140]);
        let children = 141 * CHILDREN_PER_GROUP;
        assert_eq!(groups.missing(70, None, children), Some(70));
        assert_eq!(groups.missing(140, None, children), None);
        let previous = groups.missing(140, Some(NavigationDirection::Previous), children);
        assert_eq!(previous, Some(139));
        let next = |group| groups.missing(group, Some(NavigationDirection::Next), children);
        assert_eq!(next(140), None);
        assert_eq!(next(0), Some(1));
        let before_start = groups.missing(0, Some(NavigationDirection::Previous), children);
        assert_eq!(before_start, None);
    }

    // A group that failed is asked again, and then it stays as a gap that nobody reads across.
    #[test]
    fn a_group_that_fails_leaves_a_gap() {
        let children = 4 * CHILDREN_PER_GROUP;
        let next = Some(NavigationDirection::Next);
        let mut groups = requested(&[0]);
        for _ in 0..MAXIMUM_FAILURES {
            assert_eq!(groups.missing(0, next, children), Some(1));
            groups.note(1);
            groups.note_failure(70);
            assert_eq!(groups.run(0), 0..1);
        }
        assert_eq!(groups.missing(0, next, children), None);
        groups.note(2);
        assert_eq!(groups.run(0), 0..1);
    }

    // A child that recovers is found the next time, and one that never does hides nothing else.
    #[test]
    fn a_group_with_a_gap_is_asked_again_and_then_kept() {
        let children = 4 * CHILDREN_PER_GROUP;
        let next = Some(NavigationDirection::Next);
        let mut groups = requested(&[0]);
        for time in 1..=MAXIMUM_FAILURES {
            assert_eq!(groups.missing(0, next, children), Some(1));
            groups.note(1);
            groups.note_gap(64);
            let is_kept = time == MAXIMUM_FAILURES;
            assert_eq!(groups.run(0).end, 1 + u32::from(is_kept));
        }
        assert_eq!(groups.missing(1, next, children), Some(2));
    }

    // The oldest group can be requested again after the mirror drops it.
    #[test]
    fn forgets_the_oldest_groups() {
        let all: Vec<u32> = (0..100).collect();
        let groups = requested(&all);
        assert_eq!(groups.run(50), 4..100);
        assert_eq!(groups.missing(3, None, u32::MAX), Some(3));
    }
}
