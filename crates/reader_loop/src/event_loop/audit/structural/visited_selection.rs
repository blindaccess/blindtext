//! Keeps link state responses tied to the structural selection that started them.

use application_layer::queries::VisitedLinkQueries;
use std::fmt::Write as _;
use std::task::Poll;

use crate::applications::RequestVisitedLink;
use domain::{GroupPosition, ObjectId};
use messages::command_notice::CommandNotice;

use super::{Answer, Desk, Review};

#[derive(Default)]
pub(super) struct VisitedSelection {
    request: RequestVisitedLink,
    pending: Option<PendingVisit>,
}

// Retain the selected link and its position in the current scope.
#[derive(Clone, Copy)]
struct PendingVisit {
    link: ObjectId,
    root: ObjectId,
    position: Option<GroupPosition>,
    cause: u32,
}

impl Review {
    // Ask for the visited bit without delaying cursor movement.
    pub(super) fn start_structural_visit(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        link: ObjectId,
        position: Option<GroupPosition>,
        cause: u32,
    ) -> bool {
        let Some(root) = self.active_structural_document(desk, focus) else {
            return false;
        };
        let service = desk.live.service();
        let selection = &mut self.structure.visited;
        if !service.start_visited_link(&mut selection.request, link) {
            return false;
        }
        selection.pending = Some(PendingVisit {
            link,
            root,
            position,
            cause,
        });
        true
    }

    // Discard the answer once the reader has left the page or the link.
    pub(super) fn advance_structural_visit(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
    ) -> Answer {
        let Some(pending) = self.structure.visited.pending else {
            return Answer::Nothing;
        };
        if self.active_structural_document(desk, focus) != Some(pending.root)
            || self.structure.current != Some(pending.link)
        {
            self.cancel_structural_visit(desk);
            return Answer::Nothing;
        }
        let selection = &mut self.structure.visited;
        if let Poll::Ready(visited) = desk
            .live
            .service()
            .advance_visited_link(&mut selection.request)
        {
            selection.pending = None;
            // the page may have taken it out of the dialog meanwhile
            if self.has_left_modal(desk, pending.link, pending.root) {
                return self.refuse_gone_destination(desk, pending.link, pending.cause);
            }
            // a page that has changed may have other links before this one
            let position = pending
                .position
                .filter(|_| self.is_structural_list_current(desk));
            return self.write_structural_selection(
                desk,
                pending.link,
                position,
                pending.cause,
                visited,
            );
        }
        Answer::Nothing
    }

    // Cancel speech for a link the reader has left.
    pub(super) fn cancel_structural_visit(&mut self, desk: &mut Desk) {
        let selection = &mut self.structure.visited;
        if selection.pending.take().is_some() {
            desk.live
                .service()
                .cancel_visited_link(&mut selection.request);
        }
    }

    // Tell that the page took the destination away, and leave it.
    pub(super) fn refuse_gone_destination(
        &mut self,
        desk: &mut Desk,
        object: ObjectId,
        cause: u32,
    ) -> Answer {
        self.structure.current.take_if(|current| *current == object);
        desk.phrase.clear();
        let _ = write!(desk.phrase, "{}", CommandNotice::Gone.text(desk.language));
        Answer::Phrase(cause)
    }
}
