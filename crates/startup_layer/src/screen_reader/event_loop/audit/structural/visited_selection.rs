//! Keeps link state responses tied to the structural selection that started them.

use std::error::Error;
use std::fmt::Write as _;
use std::task::Poll;

use domain::{GroupPosition, ObjectId};
use infrastructure_atspi::service::RequestVisitedLink;
use messages::command_notice::CommandNotice;

use super::ReaderLoop;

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

impl ReaderLoop {
    // Ask for the visited bit without delaying cursor movement.
    pub(super) fn start_structural_visit(
        &mut self,
        link: ObjectId,
        position: Option<GroupPosition>,
        cause: u32,
    ) -> bool {
        let Some(root) = self.active_structural_document() else {
            return false;
        };
        let service = self.live.service();
        let selection = &mut self.commands.structure.visited;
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
    pub(super) fn advance_structural_visit(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(pending) = self.commands.structure.visited.pending else {
            return Ok(());
        };
        if self.active_structural_document() != Some(pending.root)
            || self.commands.structure.current != Some(pending.link)
        {
            self.cancel_structural_visit();
            return Ok(());
        }
        let selection = &mut self.commands.structure.visited;
        if let Poll::Ready(visited) = self
            .live
            .service()
            .advance_visited_link(&mut selection.request)
        {
            selection.pending = None;
            // a page that has changed may have other links before this one
            let position = pending
                .position
                .filter(|_| self.is_structural_list_current());
            self.write_structural_selection(pending.link, position, pending.cause, visited)?;
        }
        Ok(())
    }

    // Cancel speech for a link the reader has left.
    pub(super) fn cancel_structural_visit(&mut self) {
        let selection = &mut self.commands.structure.visited;
        if selection.pending.take().is_some() {
            self.live
                .service()
                .cancel_visited_link(&mut selection.request);
        }
    }

    // Tell that the page took the destination away, and leave it.
    pub(super) fn refuse_gone_destination(
        &mut self,
        object: ObjectId,
        cause: u32,
    ) -> Result<(), Box<dyn Error>> {
        self.commands
            .structure
            .current
            .take_if(|current| *current == object);
        self.phrase.clear();
        write!(
            self.phrase,
            "{}",
            CommandNotice::Gone.text(self.voice.language())
        )?;
        self.say_response_command(cause)
    }
}
