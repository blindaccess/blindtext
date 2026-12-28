//! Jumps between document elements and lets you go through their matches.

mod modal_scope;
mod structural_background;
mod visited_selection;

use std::error::Error;

use domain::{
    GroupPosition, NavigationDirection, ObjectId, ReaderCommand, Role, State, StructuralElement,
};
use infrastructure_atspi::service::{
    CollectionOrigin, CollectionReply, RESULT_LIMIT, RequestCollection, mirror_collection,
    structural_roles,
};
use messages::web::{
    structural_boundary, structural_list_closed, structural_unready, write_structural_item,
};

use self::structural_background::StructuralBackground;
use self::visited_selection::VisitedSelection;
use super::{AuditResponse, ReaderLoop};

// Identifies the search in flight and the reason for its announcement.
#[derive(Clone, Copy)]
struct StructuralQuery {
    document: ObjectId,
    origin: CollectionOrigin,
    roles: &'static [Role],
    cause: u32,
}

// Wait for the provider or for fresh tree data before using the mirror.
#[derive(Clone, Copy)]
enum PendingStructure {
    Provider(StructuralQuery),
    Mirror(StructuralQuery),
}

// Keeps the matches of the list that has the arrows.
struct StructuralList {
    objects: Vec<ObjectId>,
    selected: usize,
    document: ObjectId,
    revision: Option<u64>,
    /// The page has no other elements of this kind.
    complete: bool,
}

impl StructuralList {
    // Translates the zero-based selection into a spoken position, if the total is known.
    fn position(&self) -> Option<GroupPosition> {
        if !self.complete {
            return None;
        }
        GroupPosition::from_index(
            u32::try_from(self.selected).ok()?,
            u32::try_from(self.objects.len()).ok()?,
        )
    }
}

// Maintains one query per reader and one destination even if it does not expose text.
#[derive(Default)]
pub(in super::super) struct StructuralNavigation {
    request: RequestCollection,
    query: Option<PendingStructure>,
    element: Option<StructuralElement>,
    current: Option<ObjectId>,
    list: Option<StructuralList>,
    visited: VisitedSelection,
    scope: Option<ObjectId>,
    background: StructuralBackground,
}

impl StructuralNavigation {
    // States whether the arrows move the selection in a list.
    pub(super) fn list_open(&self) -> bool {
        self.list.is_some()
    }
}

impl ReaderLoop {
    // Resolves web jumps and the arrows of an open list.
    pub(super) fn execute_structural_command(
        &mut self,
        command: ReaderCommand,
    ) -> Option<Result<(), Box<dyn Error>>> {
        Some(match command {
            ReaderCommand::NavigateElementStructural {
                element,
                direction_value,
            } => self.navigate_structure(element, direction_value),
            ReaderCommand::ShowListStructural(element) => self.toggle_structural_list(element),
            ReaderCommand::LinePrevious if self.commands.structure.list_open() => {
                self.move_structural_selection(NavigationDirection::Previous)
            }
            ReaderCommand::LineNext if self.commands.structure.list_open() => {
                self.move_structural_selection(NavigationDirection::Next)
            }
            _ => return None,
        })
    }

    // Requests the next or previous element from the reader's position.
    pub(super) fn navigate_structure(
        &mut self,
        element: StructuralElement,
        direction: NavigationDirection,
    ) -> Result<(), Box<dyn Error>> {
        self.sync_structural_scope();
        let Some(audit) = self.commands.audit.as_ref() else {
            return Ok(());
        };
        let position = audit.cursor.source_position(&audit.rows);
        let object = self
            .commands
            .structure
            .current
            .or_else(|| position.map(|point| point.object))
            .unwrap_or(audit.request.anchor());
        let object = self.structural_anchor(object);
        self.commands.structure.list = None;
        self.commands.structure.element = Some(element);
        if let Some(result) = self.try_indexed_jump(element, object, direction) {
            return result;
        }
        self.query_structure(element, CollectionOrigin::Relative { object, direction })
    }

    // Opens a list of the last type browsed or confirms the list's selection.
    pub(super) fn toggle_structural_list(
        &mut self,
        default: StructuralElement,
    ) -> Result<(), Box<dyn Error>> {
        self.sync_structural_scope();
        if self.commands.structure.list.take().is_some() {
            self.cancel_structural_visit();
            let cause = self.audit_cause();
            return self.announce_audit_state(structural_list_closed(self.voice.language()), cause);
        }
        let element = self.commands.structure.element.unwrap_or(default);
        self.query_structure(element, CollectionOrigin::Root)
    }

    // Sends the search to the provider with the deadline adapted to the document.
    fn query_structure(
        &mut self,
        element: StructuralElement,
        origin: CollectionOrigin,
    ) -> Result<(), Box<dyn Error>> {
        let Some(document) = self.active_structural_document() else {
            return Ok(());
        };
        let Some(roles) = structural_roles(element) else {
            return Ok(());
        };
        let query = StructuralQuery {
            document,
            origin,
            roles,
            cause: self.audit_cause(),
        };
        self.cancel_structural_query();
        let service = self.live.service();
        let structure = &mut self.commands.structure;
        if matches!(origin, CollectionOrigin::Root)
            && let Some(objects) = service.cached_collection(document, roles)
        {
            return self.present_structure(query, objects, true);
        }
        if matches!(
            service.start_collection(&mut structure.request, document, roles, origin),
            Ok(true)
        ) {
            structure.query = Some(PendingStructure::Provider(query));
            return Ok(());
        }
        self.fallback_structure(query)
    }

    // Collects a result only while its document is still current.
    pub(in super::super) fn advance_structure(&mut self) -> Result<(), Box<dyn Error>> {
        if self.commands.structure.scope.is_some() {
            self.sync_structural_scope();
        }
        self.advance_structural_visit()?;
        let Some(pending) = self.commands.structure.query else {
            return Ok(());
        };
        let query = match pending {
            PendingStructure::Provider(query) | PendingStructure::Mirror(query) => query,
        };
        if self.active_structural_document() != Some(query.document) {
            self.discard_structure();
            return Ok(());
        }
        if matches!(pending, PendingStructure::Mirror(_)) {
            return self.advance_mirror_structure(query);
        }
        let reply = self.live.service().advance_collection(
            &mut self.commands.structure.request,
            query.document,
            query.roles,
        );
        if matches!(reply, Ok(CollectionReply::Pending)) {
            return Ok(());
        }
        self.commands.structure.query = None;
        match reply {
            Ok(CollectionReply::Found(objects)) => self.present_structure(query, objects, true),
            _ => self.fallback_structure(query),
        }
    }

    // Refresh changed tree data before falling back to the mirror.
    fn fallback_structure(&mut self, query: StructuralQuery) -> Result<(), Box<dyn Error>> {
        if let Some(audit) = self.commands.audit.as_mut()
            && (audit.stale_item || audit.response.is_some())
        {
            audit
                .response
                .get_or_insert(AuditResponse::Prime(query.cause));
            self.commands.structure.query = Some(PendingStructure::Mirror(query));
            return Ok(());
        }
        self.present_mirror_structure(query)
    }

    // Wait for the active review to finish refreshing its sources.
    fn advance_mirror_structure(&mut self, query: StructuralQuery) -> Result<(), Box<dyn Error>> {
        if self
            .commands
            .audit
            .as_ref()
            .is_some_and(|audit| audit.response.is_some())
        {
            return Ok(());
        }
        self.commands.structure.query = None;
        self.fallback_structure(query)
    }

    // Present the result in the mirror's current document order.
    fn present_mirror_structure(&mut self, query: StructuralQuery) -> Result<(), Box<dyn Error>> {
        let objects = mirror_collection(
            self.live.service_ref().mirror(),
            query.document,
            query.roles,
            query.origin,
        );
        if objects.is_empty() && !self.document_indexed(query.document) {
            return self
                .announce_audit_state(structural_unready(self.voice.language()), query.cause);
        }
        let complete = self.document_indexed(query.document);
        self.present_structure(query, objects, complete)
    }

    // Announces the first result and leaves the list open if the full list was requested.
    fn present_structure(
        &mut self,
        query: StructuralQuery,
        objects: Vec<ObjectId>,
        complete: bool,
    ) -> Result<(), Box<dyn Error>> {
        let Some(&object) = objects.first() else {
            return self
                .announce_audit_state(structural_boundary(self.voice.language()), query.cause);
        };
        let position = if matches!(query.origin, CollectionOrigin::Root) {
            let list = StructuralList {
                complete: complete && objects.len() < RESULT_LIMIT,
                objects,
                selected: 0,
                document: query.document,
                revision: self
                    .live
                    .service_ref()
                    .mirror()
                    .collection_revision(query.document),
            };
            let position = list.position();
            self.commands.structure.list = Some(list);
            position
        } else {
            None
        };
        self.say_structural_item(object, position, query.cause)
    }

    // Advances within the list keeping the choice when reaching the end.
    pub(super) fn move_structural_selection(
        &mut self,
        direction: NavigationDirection,
    ) -> Result<(), Box<dyn Error>> {
        self.sync_structural_scope();
        let cause = self.audit_cause();
        let Some(list) = self.commands.structure.list.as_mut() else {
            return Ok(());
        };
        let mirror = self.live.service_ref().mirror();
        if list.revision != mirror.collection_revision(list.document) {
            self.commands.structure.list = None;
            self.cancel_structural_visit();
            return self.announce_audit_state(structural_list_closed(self.voice.language()), cause);
        }
        let total = list.objects.len();
        list.selected = match direction {
            NavigationDirection::Previous => list.selected.saturating_sub(1),
            NavigationDirection::Next => list.selected.saturating_add(1).min(total - 1),
        };
        let object = list.objects[list.selected];
        let position = list.position();
        self.say_structural_item(object, position, cause)
    }

    // Tell whether the elements of the page are still those of the list.
    fn is_structural_list_current(&self) -> bool {
        let mirror = self.live.service_ref().mirror();
        let list = self.commands.structure.list.as_ref();
        list.is_some_and(|list| list.revision == mirror.collection_revision(list.document))
    }

    // Move the cursor before querying the selected link.
    fn say_structural_item(
        &mut self,
        object: ObjectId,
        position: Option<GroupPosition>,
        cause: u32,
    ) -> Result<(), Box<dyn Error>> {
        self.cancel_structural_visit();
        let Some(view) = self.live.service_ref().mirror().accessible_object(object) else {
            return self.refuse_gone_destination(object, cause);
        };
        let link = view.role == Role::Link;
        self.locate_structural_item(object);
        if link && self.start_structural_visit(object, position, cause) {
            return Ok(());
        }
        self.write_structural_selection(object, position, cause, None)
    }

    // Align review with the destination while retaining its accessible ID.
    fn locate_structural_item(&mut self, object: ObjectId) {
        if let Some(audit) = self.commands.audit.as_mut() {
            audit.place_cursor(self.live.service_ref().mirror(), object);
        }
        self.commands.structure.current = Some(object);
    }

    // Speak using a fresh visited bit when the provider supplied it.
    fn write_structural_selection(
        &mut self,
        object: ObjectId,
        position: Option<GroupPosition>,
        cause: u32,
        visited: Option<bool>,
    ) -> Result<(), Box<dyn Error>> {
        let Some(view) = self.live.service_ref().mirror().accessible_object(object) else {
            return self.refuse_gone_destination(object, cause);
        };
        let mut view = view.as_domain();
        match visited {
            Some(true) => view.states.insert_item(State::Visited),
            Some(false) => view.states.remove_from(State::Visited),
            None => {}
        }
        self.phrase.clear();
        write_structural_item(&mut self.phrase, self.voice.language(), view, position)?;
        self.say_response_command(cause)
    }

    // Leave the jump that is on its way.
    fn cancel_structural_query(&mut self) {
        self.cancel_structural_visit();
        let structure = &mut self.commands.structure;
        self.live
            .service()
            .cancel_collection(&mut structure.request);
        structure.query = None;
    }

    // Give the position back to the cursor, which a late jump must not move any more.
    pub(super) fn release_structural_position(&mut self) {
        self.cancel_structural_query();
        self.commands.structure.current = None;
    }

    // Discards the query and its selection when browsing of the document stops.
    pub(super) fn discard_structure(&mut self) {
        self.release_structural_position();
        let structure = &mut self.commands.structure;
        structure.list = None;
        structure.element = None;
        structure.scope = None;
    }
}
