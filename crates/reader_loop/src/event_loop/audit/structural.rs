//! Jumps between document elements and lets you go through their matches.

mod list;
mod modal_scope;
mod structural_background;
mod visited_selection;

use crate::applications::RequestCollection;
use accessible_mirror::page_order::{
    CollectionOrigin, RESULT_LIMIT, known_collection, structural_roles,
};
use application_layer::queries::{AskedReview, CollectionQueries, Reply};
use domain::{
    GroupPosition, NavigationDirection, ObjectId, ReaderCommand, Role, State, StructuralElement,
};
use messages::web::{structural_boundary, structural_unready, write_structural_item};

use self::list::StructuralList;
use self::structural_background::StructuralBackground;
use self::visited_selection::VisitedSelection;
use super::super::desk::{Answer, Desk};
use super::{AuditResponse, Review};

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
    // Tell whether a jump is on its way, or the elements belong to a dialog that may change.
    pub(super) const fn is_busy(&self) -> bool {
        self.query.is_some() || self.scope.is_some()
    }

    // States whether the arrows move the selection in a list.
    pub(super) fn list_open(&self) -> bool {
        self.list.is_some()
    }
}

impl Review {
    // Resolves web jumps and the arrows of an open list.
    pub(super) fn execute_structural_command(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        command: ReaderCommand,
    ) -> Option<Answer> {
        Some(match command {
            ReaderCommand::NavigateElementStructural {
                element,
                direction_value,
            } => self.navigate_structure(desk, focus, element, direction_value),
            ReaderCommand::ShowListStructural(element) => {
                self.toggle_structural_list(desk, focus, element)
            }
            ReaderCommand::LinePrevious if self.structure.list_open() => {
                self.move_structural_selection(desk, focus, NavigationDirection::Previous)
            }
            ReaderCommand::LineNext if self.structure.list_open() => {
                self.move_structural_selection(desk, focus, NavigationDirection::Next)
            }
            _ => return None,
        })
    }

    // Requests the next or previous element from the reader's position.
    pub(super) fn navigate_structure(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        element: StructuralElement,
        direction: NavigationDirection,
    ) -> Answer {
        self.sync_structural_scope(desk, focus);
        let Some(audit) = self.view.as_ref() else {
            return Answer::Nothing;
        };
        let position = audit.cursor.source_position(&audit.rows);
        let object = self
            .structure
            .current
            .or_else(|| position.map(|point| point.object))
            .unwrap_or(audit.request.anchor());
        let object = self.structural_anchor(desk, focus, object);
        self.structure.list = None;
        self.structure.element = Some(element);
        if let Some(result) = self.try_indexed_jump(desk, focus, element, object, direction) {
            return result;
        }
        self.query_structure(
            desk,
            focus,
            element,
            CollectionOrigin::Relative { object, direction },
        )
    }

    // Sends the search to the provider with the deadline adapted to the document.
    fn query_structure(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        element: StructuralElement,
        origin: CollectionOrigin,
    ) -> Answer {
        let Some(document) = self.active_structural_document(desk, focus) else {
            return Answer::Nothing;
        };
        let Some(roles) = structural_roles(element) else {
            return Answer::Nothing;
        };
        let query = StructuralQuery {
            document,
            origin,
            roles,
            cause: desk.new_cause(),
        };
        self.cancel_structural_query(desk);
        let service = desk.live.service();
        let structure = &mut self.structure;
        if matches!(origin, CollectionOrigin::Root)
            && let Some(objects) = service.cached_collection(document, roles)
        {
            return self.present_structure(desk, focus, query, objects, true);
        }
        if matches!(
            service.start_collection(&mut structure.request, document, roles, origin),
            Ok(true)
        ) {
            structure.query = Some(PendingStructure::Provider(query));
            return Answer::Nothing;
        }
        self.fallback_structure(desk, focus, query)
    }

    // Collects a result only while its document is still current.
    pub(in super::super) fn advance_structure(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
    ) -> Answer {
        if self.structure.scope.is_some() {
            self.sync_structural_scope(desk, focus);
        }
        let visit = self.advance_structural_visit(desk, focus);
        if visit != Answer::Nothing {
            return visit;
        }
        let Some(pending) = self.structure.query else {
            return Answer::Nothing;
        };
        let query = match pending {
            PendingStructure::Provider(query) | PendingStructure::Mirror(query) => query,
        };
        if self.active_structural_document(desk, focus) != Some(query.document) {
            self.discard_structure(desk);
            return Answer::Nothing;
        }
        if matches!(pending, PendingStructure::Mirror(_)) {
            return self.advance_mirror_structure(desk, focus, query);
        }
        let reply = desk.live.service().advance_collection(
            &mut self.structure.request,
            query.document,
            query.roles,
        );
        if matches!(reply, Ok(Reply::Pending)) {
            return Answer::Nothing;
        }
        self.structure.query = None;
        match reply {
            Ok(Reply::Ready(objects)) => self.present_structure(desk, focus, query, objects, true),
            _ => self.fallback_structure(desk, focus, query),
        }
    }

    // Refresh changed tree data before falling back to the mirror.
    fn fallback_structure(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        query: StructuralQuery,
    ) -> Answer {
        if let Some(audit) = self.view.as_mut()
            && (audit.stale_item || audit.response.is_some())
        {
            audit
                .response
                .get_or_insert(AuditResponse::Prime(query.cause));
            self.structure.query = Some(PendingStructure::Mirror(query));
            return Answer::Nothing;
        }
        self.present_mirror_structure(desk, focus, query)
    }

    // Wait for the active review to finish refreshing its sources.
    fn advance_mirror_structure(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        query: StructuralQuery,
    ) -> Answer {
        if self
            .view
            .as_ref()
            .is_some_and(|audit| audit.response.is_some())
        {
            return Answer::Nothing;
        }
        self.structure.query = None;
        self.fallback_structure(desk, focus, query)
    }

    // Present the result in the mirror's current document order.
    fn present_mirror_structure(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        query: StructuralQuery,
    ) -> Answer {
        let objects = known_collection(
            desk.live.service_ref().mirror(),
            query.document,
            query.roles,
            query.origin,
        );
        if objects.is_empty() && !self.document_indexed(desk, query.document) {
            return desk.say(structural_unready(desk.language), query.cause);
        }
        let complete = self.document_indexed(desk, query.document);
        self.present_structure(desk, focus, query, objects, complete)
    }

    // Announces the first result and leaves the list open if the full list was requested.
    fn present_structure(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        query: StructuralQuery,
        objects: Vec<ObjectId>,
        complete: bool,
    ) -> Answer {
        let Some(&object) = objects.first() else {
            return desk.say(structural_boundary(desk.language), query.cause);
        };
        let position = if matches!(query.origin, CollectionOrigin::Root) {
            let list = StructuralList {
                complete: complete && objects.len() < RESULT_LIMIT,
                objects,
                selected: 0,
                document: query.document,
                revision: desk
                    .live
                    .service_ref()
                    .mirror()
                    .collection_revision(query.document),
            };
            let position = list.position();
            self.structure.list = Some(list);
            position
        } else {
            None
        };
        self.say_structural_item(desk, focus, object, position, query.cause)
    }

    // Move the cursor before querying the selected link.
    fn say_structural_item(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        object: ObjectId,
        position: Option<GroupPosition>,
        cause: u32,
    ) -> Answer {
        self.cancel_structural_visit(desk);
        let Some(view) = desk.live.service_ref().mirror().accessible_object(object) else {
            return self.refuse_gone_destination(desk, object, cause);
        };
        let link = view.role == Role::Link;
        self.locate_structural_item(desk, object);
        if link && self.start_structural_visit(desk, focus, object, position, cause) {
            return Answer::Nothing;
        }
        self.write_structural_selection(desk, object, position, cause, None)
    }

    // Align review with the destination while retaining its accessible ID.
    fn locate_structural_item(&mut self, desk: &mut Desk, object: ObjectId) {
        if let Some(audit) = self.view.as_mut() {
            audit.place_cursor(desk.live.service_ref().mirror(), object);
        }
        self.structure.current = Some(object);
    }

    // Speak using a fresh visited bit when the provider supplied it.
    fn write_structural_selection(
        &mut self,
        desk: &mut Desk,
        object: ObjectId,
        position: Option<GroupPosition>,
        cause: u32,
        visited: Option<bool>,
    ) -> Answer {
        let Some(view) = desk.live.service_ref().mirror().accessible_object(object) else {
            return self.refuse_gone_destination(desk, object, cause);
        };
        let mut view = view.as_domain();
        match visited {
            Some(true) => view.states.insert_item(State::Visited),
            Some(false) => view.states.remove_from(State::Visited),
            None => {}
        }
        desk.phrase.clear();
        let _ = write_structural_item(&mut desk.phrase, desk.language, view, position);
        Answer::Phrase(cause)
    }

    // Leave the jump that is on its way.
    fn cancel_structural_query(&mut self, desk: &mut Desk) {
        self.cancel_structural_visit(desk);
        let structure = &mut self.structure;
        desk.live
            .service()
            .cancel_collection(&mut structure.request);
        structure.query = None;
    }

    // Give the position back to the cursor, which a late jump must not move any more.
    pub(super) fn release_structural_position(&mut self, desk: &mut Desk) {
        self.cancel_structural_query(desk);
        self.structure.current = None;
    }

    // Discards the query and its selection when browsing of the document stops.
    pub(super) fn discard_structure(&mut self, desk: &mut Desk) {
        self.release_structural_position(desk);
        let structure = &mut self.structure;
        structure.list = None;
        structure.element = None;
        structure.scope = None;
    }
}
