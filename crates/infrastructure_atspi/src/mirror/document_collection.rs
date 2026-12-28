//! Stores Collection matches by document and criterion.

use std::collections::VecDeque;

use domain::{ObjectId, Role};

use super::table::option_flags;
use super::{ApplicationId, ErrorMirror, Mirror, ViewObject};

const MAXIMUM_COLLECTIONS: usize = 8;

// Keeps the identifiers and the application that published them.
#[derive(Debug)]
struct CollectionEntry {
    application: ApplicationId,
    document: ObjectId,
    roles: &'static [Role],
    objects: Vec<ObjectId>,
}

// Limits the memory of the full searches that are reused.
#[derive(Debug)]
pub(super) struct DocumentCollection {
    revisions: Vec<u64>,
    /// How many objects of a structure have come by themselves to each application.
    additions: Vec<u64>,
    entries: VecDeque<CollectionEntry>,
}

impl DocumentCollection {
    // Reserves the revisions of the applications before receiving events.
    pub(super) fn new_item(applications: usize) -> Result<Self, ErrorMirror> {
        let mut revisions = Vec::new();
        revisions
            .try_reserve_exact(applications)
            .map_err(|_| ErrorMirror::WithoutMemory)?;
        revisions.resize(applications, 0);
        let mut additions = Vec::new();
        additions
            .try_reserve_exact(applications)
            .map_err(|_| ErrorMirror::WithoutMemory)?;
        additions.resize(applications, 0);
        Ok(Self {
            revisions,
            additions,
            entries: VecDeque::new(),
        })
    }

    // Expires all searches of the application that changed its tree.
    pub(super) fn invalidate(&mut self, application: ApplicationId) {
        if let Some(revision) = self.revisions.get_mut(usize::from(application.0)) {
            *revision = revision.wrapping_add(1);
        }
        self.entries
            .retain(|entry| entry.application != application);
    }

    // Drop the lists that lack an object that has just come. One that came for a list is in it.
    pub(super) fn note_new_object(
        &mut self,
        application: ApplicationId,
        object: ObjectId,
        role: Role,
    ) {
        self.entries.retain(|entry| {
            entry.application != application
                || !entry.roles.contains(&role)
                || entry.objects.contains(&object)
        });
    }

    // Count an object that an index of the document could lack.
    pub(super) fn note_addition(&mut self, application: ApplicationId) {
        if let Some(additions) = self.additions.get_mut(usize::from(application.0)) {
            *additions = additions.wrapping_add(1);
        }
    }

    // Expire structural answers when the event stream has a gap.
    pub(super) fn invalidate_all(&mut self) {
        for revision in &mut self.revisions {
            *revision = revision.wrapping_add(1);
        }
        self.entries.clear();
    }
}

impl Mirror {
    // Read one bounded range of application slots without a retained borrow.
    pub(crate) fn objects_in_slots(
        &self,
        application: ApplicationId,
        slots: std::ops::Range<usize>,
    ) -> impl Iterator<Item = ViewObject<'_>> {
        let table = self.table(application);
        slots
            .filter_map(move |index| table?.slot_index(u32::try_from(index).ok()?))
            .filter_map(|slot| ObjectId::new_item(slot.id))
            .filter_map(|id| self.accessible_object(id))
    }

    // Update known sibling indices from a complete, current child list.
    pub(crate) fn remember_child_order<'a>(
        &mut self,
        parent: ObjectId,
        paths: impl Iterator<Item = &'a str>,
    ) {
        let Some((table, _)) = self
            .application_of(parent)
            .and_then(|application| self.table_and_shared(application))
        else {
            return;
        };
        for (index, path) in (0_i32..).zip(paths) {
            let position = table.look_up(path).filter(|position| {
                table.slot_index(*position).is_some_and(|child| {
                    child.parent_node == parent.input_value()
                        && !child.has(option_flags::OBSOLETE_PARENT | option_flags::DEFUNCT)
                })
            });
            // the place of a child of another parent stays as old as it was
            if let Some(child) = position.and_then(|position| table.slot_in_order(position)) {
                child.item_index = index;
                child.option_flags &= !option_flags::OBSOLETE_INDEX;
            }
        }
    }

    // The objects of a structure that have come by themselves until now.
    pub(crate) fn structural_additions(&self, application: ApplicationId) -> u64 {
        let additions = &self.document_collection.additions;
        additions
            .get(usize::from(application.0))
            .copied()
            .unwrap_or_default()
    }

    // Captures the revision to discard replies prior to a change.
    #[must_use]
    pub fn collection_revision(&self, document: ObjectId) -> Option<u64> {
        let application = self.accessible_object(document)?.application_layer;
        self.document_collection
            .revisions
            .get(usize::from(application.0))
            .copied()
    }

    // Reuses a full search with the same root and the same roles.
    pub(crate) fn cached_collection(
        &self,
        document: ObjectId,
        roles: &[Role],
    ) -> Option<&[ObjectId]> {
        self.document_collection
            .entries
            .iter()
            .find(|entry| entry.document == document && entry.roles == roles)
            .map(|entry| entry.objects.as_slice())
    }

    // Stores the full result until the next tree mutation.
    pub(crate) fn remember_collection(
        &mut self,
        document: ObjectId,
        roles: &'static [Role],
        objects: Vec<ObjectId>,
    ) {
        let Some(view) = self.accessible_object(document) else {
            return;
        };
        let application = view.application_layer;
        let entries = &mut self.document_collection.entries;
        entries.retain(|entry| entry.document != document || entry.roles != roles);
        if entries.len() == MAXIMUM_COLLECTIONS {
            entries.pop_front();
        }
        entries.push_back(CollectionEntry {
            application,
            document,
            roles,
            objects,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mirror::LimitsMirror;

    // A heading that comes later ends the list that lacks it, even an empty one, and no other.
    #[test]
    fn an_object_that_comes_later_ends_the_lists_without_it() {
        let mut mirror = Mirror::new_item(LimitsMirror::default()).unwrap();
        let application = mirror.register_application(":1.7").unwrap();
        let [document, heading, other] = ["/page", "/heading", "/other"].map(|path| {
            let mut object = mirror.edit(":1.7", path).unwrap();
            object.index_card("", "", 0, Some((":1.7", "/window")));
            object.role(Role::DocumentWeb.input_value());
            object.states(domain::StateSet::default());
            object.interfaces(crate::mirror::interfaces::Interfaces::default());
            object.id().unwrap()
        });
        let is_cached =
            |mirror: &Mirror, roles| mirror.cached_collection(document, roles).is_some();
        let lists: [(&'static [Role], Vec<ObjectId>); 3] = [
            (&[Role::Title], vec![heading]),
            (&[Role::Title, Role::Link], Vec::new()),
            (&[Role::Link], Vec::new()),
        ];
        for (roles, objects) in lists {
            mirror.remember_collection(document, roles, objects);
        }
        let collection = &mut mirror.document_collection;
        collection.note_new_object(application, heading, Role::Title);
        assert!(is_cached(&mirror, &[Role::Title]) && is_cached(&mirror, &[Role::Link]));
        assert!(!is_cached(&mirror, &[Role::Title, Role::Link]));
        let collection = &mut mirror.document_collection;
        collection.note_new_object(application, other, Role::Title);
        assert!(!is_cached(&mirror, &[Role::Title]) && is_cached(&mirror, &[Role::Link]));
    }
}
