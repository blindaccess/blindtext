//! Looks for structural elements in the provider and in the mirror.

use std::time::{Duration, Instant};

use domain::{NavigationDirection, ObjectId, Role, TextFixed, object_current};
use infrastructure_dbus::DirectoryPath;

use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual};
use super::object_child::copy_children;
use super::window_review::targets::document_order;
use super::{BatchFocus, CAPACITY_REFERENCE, StateBatchFocus};
use crate::batch::{ArgumentsBatch, ArgumentsCollection, CollectionSearch};
use crate::generated::constants::INTERFACE_ORG_A11Y_ATSPI_COLLECTION;
use crate::input_event::ReferenceObject;
use crate::mirror::{Mirror, ViewObject, table::option_flags};
use crate::navigation_target::web_document;
use crate::service::{ErrorService, ServiceMirror};

/// Elements that one list can hold. A list of this size may have been cut.
pub const RESULT_LIMIT: usize = 512;
const TARGET_TIMEOUT: Duration = Duration::from_secs(3);
// Browsers walk the whole page, which takes seconds with thousands of paragraphs.
const SEARCH_TIMEOUT: Duration = Duration::from_secs(5);

/// Scope of the search in a known document.
#[derive(Clone, Copy)]
pub enum CollectionOrigin {
    Root,
    Relative {
        object: ObjectId,
        direction: NavigationDirection,
    },
}

/// Result of the query at the provider.
pub enum CollectionReply {
    Pending,
    Found(Vec<ObjectId>),
    Unavailable,
}

/// Keeps the query and the paths received until their membership is verified.
pub struct RequestCollection {
    request: RequestIndividual,
    paths: Vec<TextFixed<CAPACITY_REFERENCE>>,
    full_query: bool,
    revision: Option<u64>,
    /// The last object that the mirror had when the list was asked.
    newest: u32,
    target: Option<(Box<BatchFocus>, Instant)>,
}

impl RequestCollection {
    /// Prepares the buffers for the bounded results.
    #[must_use]
    pub fn new_item() -> Self {
        Self {
            request: RequestIndividual::new_item(),
            paths: Vec::new(),
            full_query: false,
            revision: None,
            newest: 0,
            target: None,
        }
    }
}

impl ServiceMirror {
    /// Asks the document for the list or its match nearest to the anchor.
    ///
    /// # Errors
    /// The bus rejected the request or the reference stopped being available.
    pub fn start_collection(
        &mut self,
        request: &mut RequestCollection,
        document: ObjectId,
        roles: &'static [Role],
        origin: CollectionOrigin,
    ) -> Result<bool, ErrorService> {
        let Some((sender, file_path)) = self.mirror().reference(document) else {
            return Ok(false);
        };
        let (sender, file_path) = (sender.to_owned(), file_path.to_owned());
        let anchor = match origin {
            CollectionOrigin::Root => None,
            CollectionOrigin::Relative { object, .. } => {
                selected_path(self.mirror(), document, object).map(str::to_owned)
            }
        };
        let Some(search) = collection_search(origin, anchor.as_deref()) else {
            return Ok(false);
        };
        let call = ArgumentsCollection { search, roles };
        self.cancel_target(request);
        request.full_query = matches!(origin, CollectionOrigin::Root);
        request.revision = self.mirror().collection_revision(document);
        request.newest = self.mirror().newest_object();
        request.paths.resize(RESULT_LIMIT, TextFixed::new_item());
        self.send_individual_with_timeout(
            &mut request.request,
            ReferenceObject {
                sender: &sender,
                file_path: &file_path,
            },
            MethodIndividual {
                interface: INTERFACE_ORG_A11Y_ATSPI_COLLECTION,
                member: call.member(),
                call_arguments: ArgumentsBatch::Collection(call),
            },
            SEARCH_TIMEOUT,
        )?;
        Ok(true)
    }

    /// Collects only current objects of the queried document.
    ///
    /// # Errors
    /// The connection failed while the matches were being collected.
    pub fn advance_collection(
        &mut self,
        request: &mut RequestCollection,
        document: ObjectId,
        roles: &'static [Role],
    ) -> Result<CollectionReply, ErrorService> {
        let Some(sender) = self.collection_sender(request, document) else {
            self.cancel_collection(request);
            return Ok(CollectionReply::Unavailable);
        };
        if request.target.is_some() {
            return self.advance_target(request, &sender, document, roles);
        }
        let result = self.advance_individual(&mut request.request, |message| {
            request.paths.fill(TextFixed::new_item());
            copy_children(message, &sender, &mut request.paths)
        })?;
        Ok(match result {
            EndIndividual::InProgress => CollectionReply::Pending,
            EndIndividual::Response(Some(false))
                if self.load_target(request, &sender, document) =>
            {
                CollectionReply::Pending
            }
            EndIndividual::Response(Some(false)) => {
                let found = self.collection_matches(&request.paths, &sender, document, roles);
                if request.full_query
                    && let CollectionReply::Found(objects) = &found
                    && !self.lacks_known_object(request.newest, objects, document, roles)
                {
                    self.mirror
                        .remember_collection(document, roles, objects.clone());
                }
                found
            }
            _ => CollectionReply::Unavailable,
        })
    }

    // Tell whether the mirror knows an object of the list that is not there, because its card came
    // during the search. A full list lacks others anyway, so only the newest ones count.
    fn lacks_known_object(
        &self,
        newest: u32,
        objects: &[ObjectId],
        document: ObjectId,
        roles: &[Role],
    ) -> bool {
        let mirror = self.mirror();
        let Some(application) = mirror.application_of(document) else {
            return true;
        };
        mirror
            .objects_of(application)
            .filter(|view| objects.len() < RESULT_LIMIT || view.id.input_value() > newest)
            .filter(|view| matches_role(view, roles))
            .filter(|view| !objects.contains(&view.id))
            .any(|view| selected_path(mirror, document, view.id).is_some())
    }

    // Find the provider unless a full list no longer describes the document.
    fn collection_sender(&self, request: &RequestCollection, document: ObjectId) -> Option<String> {
        let mirror = self.mirror();
        if request.full_query && request.revision != mirror.collection_revision(document) {
            return None;
        }
        mirror
            .reference(document)
            .map(|(sender, _)| sender.to_owned())
    }

    // Fetch a jump target that the mirror does not know yet or knows without a name.
    fn load_target(
        &mut self,
        request: &mut RequestCollection,
        sender: &str,
        document: ObjectId,
    ) -> bool {
        let Some(path) = request.paths.first().filter(|path| !path.is_empty()) else {
            return false;
        };
        if request.full_query || self.target_known(sender, path.as_str(), document) {
            return false;
        }
        let mut target = Box::new(BatchFocus::new_item());
        let started = self
            .restart_batch_focus(&mut target, sender, path.as_str())
            .is_ok();
        request.target = started.then(|| (target, Instant::now() + TARGET_TIMEOUT));
        started
    }

    // Keep asking for the target while a slow provider recovers.
    fn advance_target(
        &mut self,
        request: &mut RequestCollection,
        sender: &str,
        document: ObjectId,
        roles: &'static [Role],
    ) -> Result<CollectionReply, ErrorService> {
        let (Some((target, deadline)), Some(path)) =
            (request.target.as_mut(), request.paths.first())
        else {
            return Ok(CollectionReply::Unavailable);
        };
        let StateBatchFocus::Completed(outcome) = self.advance_batch_focus(target)? else {
            return Ok(CollectionReply::Pending);
        };
        // Without a name, a complete answer is enough: asking again would only bring silence.
        let ready = self.target_known(sender, path.as_str(), document)
            || !outcome.deadline_elapsed && self.target_placed(sender, path.as_str(), document);
        if !ready && Instant::now() < *deadline {
            if !self.omitted_item(sender) {
                self.restart_batch_focus(target, sender, path.as_str())?;
            }
            return Ok(CollectionReply::Pending);
        }
        request.target = None;
        Ok(self.collection_matches(&request.paths, sender, document, roles))
    }

    // Check that a target can be placed in the document and spoken by name.
    fn target_known(&self, sender: &str, path: &str, document: ObjectId) -> bool {
        let mirror = self.mirror();
        mirror.id_de(sender, path).is_some_and(|id| {
            selected_path(mirror, document, id).is_some()
                && mirror
                    .accessible_object(id)
                    .and_then(|view| view.as_domain().object_name)
                    .is_some_and(|name| !name.is_empty())
        })
    }

    // Check only that a target can be placed in the document.
    fn target_placed(&self, sender: &str, path: &str, document: ObjectId) -> bool {
        let mirror = self.mirror();
        mirror
            .id_de(sender, path)
            .is_some_and(|id| selected_path(mirror, document, id).is_some())
    }

    // Stop loading a target that nobody waits for.
    fn cancel_target(&mut self, request: &mut RequestCollection) {
        if let Some((mut target, _)) = request.target.take() {
            self.cancel_batch_focus(&mut target);
        }
    }

    /// Recovers a previous list if its objects keep the role and the document.
    #[must_use]
    pub fn cached_collection(&self, document: ObjectId, roles: &[Role]) -> Option<Vec<ObjectId>> {
        let mirror = self.mirror();
        let objects = mirror.cached_collection(document, roles)?;
        objects
            .iter()
            .copied()
            .all(|id| {
                mirror
                    .accessible_object(id)
                    .is_some_and(|view| matches_role(&view, roles))
                    && selected_path(mirror, document, id).is_some()
            })
            .then(|| objects.to_vec())
    }

    // Discards the whole reply if it contains a reference out of scope.
    fn collection_matches(
        &self,
        paths: &[TextFixed<CAPACITY_REFERENCE>],
        sender: &str,
        document: ObjectId,
        roles: &[Role],
    ) -> CollectionReply {
        let mirror = self.mirror();
        let mut matches = Vec::new();
        for path in paths.iter().take_while(|path| !path.is_empty()) {
            let Some(id) = mirror.id_de(sender, path.as_str()) else {
                return CollectionReply::Unavailable;
            };
            if !mirror
                .accessible_object(id)
                .is_some_and(|view| matches_role(&view, roles))
                || selected_path(mirror, document, id).is_none()
            {
                return CollectionReply::Unavailable;
            }
            if !matches.contains(&id) {
                matches.push(id);
            }
        }
        CollectionReply::Found(matches)
    }

    /// Releases the turn when changing document or requesting another jump.
    pub fn cancel_collection(&mut self, request: &mut RequestCollection) {
        self.cancel_target(request);
        self.cancel_individual(&mut request.request);
    }
}

impl Default for RequestCollection {
    fn default() -> Self {
        Self::new_item()
    }
}

// Resolves the same traversal over the current order of the mirror.
#[must_use]
pub fn mirror_collection(
    mirror: &Mirror,
    document: ObjectId,
    roles: &[Role],
    origin: CollectionOrigin,
) -> Vec<ObjectId> {
    let Some(root) = mirror.accessible_object(document) else {
        return Vec::new();
    };
    let containing_document = web_document(mirror, document);
    let matches = mirror
        .objects_of(root.application_layer)
        .filter(|view| matches_role(view, roles))
        .filter(|view| {
            containing_document.is_some() && web_document(mirror, view.id) == containing_document
        })
        .filter_map(|view| document_order(mirror, view.id, document).map(|order| (order, view.id)));
    match origin {
        CollectionOrigin::Root => {
            let mut ordered: Vec<_> = matches.collect();
            ordered.sort_unstable();
            ordered
                .into_iter()
                .take(RESULT_LIMIT)
                .map(|(_, id)| id)
                .collect()
        }
        CollectionOrigin::Relative { object, direction } => {
            let Some(anchor) = document_order(mirror, object, document) else {
                return Vec::new();
            };
            let nearest = match direction {
                NavigationDirection::Next => matches.filter(|(order, _)| *order > anchor).min(),
                NavigationDirection::Previous => matches.filter(|(order, _)| *order < anchor).max(),
            };
            nearest.into_iter().map(|(_, id)| id).collect()
        }
    }
}

// Accepts only known and current roles that the user can traverse.
pub(super) fn matches_role(view: &ViewObject<'_>, roles: &[Role]) -> bool {
    !view.obsolete(option_flags::OBSOLETE_ROLE | option_flags::OBSOLETE_STATES)
        && object_current(view.states)
        && view.role != Role::FieldOfPassword
        && roles.contains(&view.role)
}

// Restricts the references to the document and to ancestors with current metadata.
fn selected_path(mirror: &Mirror, document: ObjectId, object: ObjectId) -> Option<&str> {
    if web_document(mirror, object) != Some(web_document(mirror, document)?) {
        return None;
    }
    document_order(mirror, object, document)?;
    mirror.reference(object).map(|(_, path)| path)
}

// Validates the initial path and adds it to the corresponding signature.
fn collection_search(origin: CollectionOrigin, path: Option<&str>) -> Option<CollectionSearch<'_>> {
    match origin {
        CollectionOrigin::Root => Some(CollectionSearch::All),
        CollectionOrigin::Relative { direction, .. } => {
            let path = DirectoryPath::new_instance(path?.as_bytes()).ok()?;
            Some(match direction {
                NavigationDirection::Next => CollectionSearch::From(path),
                NavigationDirection::Previous => CollectionSearch::To(path),
            })
        }
    }
}
