//! Walks the accessible tree without moving the application's focus.

mod activation;
mod moves;
mod table;

use self::activation::ObjectActivation;
use self::moves::DestinationQuery;
pub(super) use self::moves::ObjectMove;
use self::table::TableNavigation;
use accessible_mirror::{ViewObject, option_flags};

use std::fmt::Write as _;

use crate::applications::BatchFocus;
use crate::applications::RequestObjectChild;
use application_layer::{
    known_objects::ancestry::{safe_view, sibling_anchor, simplify},
    queries::{CardQueries, ChildQueries, Search, StateBatchFocus},
};
use domain::{ObjectAddress, ObjectId, PresentationData, ReferenceObject, TextFixed};
use messages::screen_reader::object_navigation_unavailable;
use messages::{text_data_for_role_in, write_reader_text};

use super::super::desk::{Answer, Desk};

const REFERENCE_BYTES: usize = 256;

#[derive(Default)]
pub(in super::super) struct Navigator {
    cursor: Option<ObjectId>,
    move_request: Option<PendingObjectMove>,
    /// The focus that the move on its way started from, if it did not start from the navigator.
    move_from: Option<ObjectAddress>,
    activation: Option<Box<ObjectActivation>>,
    table: TableNavigation,
}

pub(super) enum PendingObjectMove {
    Child {
        request: Box<RequestObjectChild>,
        bus: String,
        cause: u32,
    },
    Token {
        batch: Box<BatchFocus>,
        bus: String,
        path: String,
        cause: u32,
    },
    // The place of the current object, asked again before moving.
    Order {
        batch: Box<BatchFocus>,
        direction: ObjectMove,
        cause: u32,
    },
}

impl Navigator {
    // Tell whether something that the user asked is on its way.
    pub(super) const fn is_busy(&self) -> bool {
        self.move_request.is_some() || self.activation.is_some() || self.table.is_busy()
    }

    // Go on with what the user asked. A new key leaves what was asked before, so only one has an answer.
    pub(super) fn advance(&mut self, desk: &mut Desk, focus: Option<ObjectId>) -> Answer {
        self.leave_old_move(desk);
        let parts = [
            self.advance_object_navigation(desk),
            self.advance_object_activation(desk, focus),
            self.advance_table_navigation(desk, focus),
        ];
        let mut answers = parts.into_iter().filter(|part| *part != Answer::Nothing);
        answers.next().unwrap_or(Answer::Nothing)
    }

    // A new key leaves the answers that are on their way. An activation already sent goes on.
    pub(in super::super) fn note_key(&mut self, desk: &mut Desk) {
        self.cancel_object_move(desk);
        self.cancel_table_navigation(desk);
        self.cancel_activation_lookup(desk);
    }

    // Discards identifiers that belonged to the previous connection.
    pub(in super::super) fn discard_object_navigation(&mut self, desk: &mut Desk) {
        self.cancel_object_move(desk);
        self.discard_object_activation(desk);
        self.cancel_table_navigation(desk);
        self.forget_table_cell();
        self.forget_fixed_headers();
        self.cursor = None;
    }

    // Move at once, or after learning the place of an object whose siblings have changed.
    pub(super) fn navigate_object(&mut self, desk: &mut Desk, direction: ObjectMove) -> Answer {
        let cause = desk.new_cause();
        let focus = desk.focus_address();
        self.move_from = focus.filter(|_| self.starts_at_focus(desk, direction));
        let mirror = desk.live.service_ref().mirror();
        let misplaced = self
            .navigated_object(desk, direction)
            .filter(|_| matches!(direction, ObjectMove::Previous | ObjectMove::Next))
            .map(|view| sibling_anchor(mirror, view))
            .filter(|view| view.obsolete(option_flags::OBSOLETE_INDEX))
            .and_then(|view| mirror.reference(view.id))
            .map(|(bus, path)| (bus.to_owned(), path.to_owned()));
        if let Some((bus, path)) = misplaced
            && let Ok(batch) = desk.live.service().start_batch_focus(&bus, &path)
        {
            self.move_request = Some(PendingObjectMove::Order {
                batch: Box::new(batch),
                direction,
                cause,
            });
            return Answer::Nothing;
        }
        self.move_object(desk, direction, cause)
    }

    // The object where the navigator is, while it can be read.
    fn object_of_navigator<'d>(&self, desk: &'d Desk) -> Option<ViewObject<'d>> {
        let mirror = desk.live.service_ref().mirror();
        let object = mirror.accessible_object(self.cursor?);
        object.filter(safe_view)
    }

    // Tell whether a move starts at the focus, and not where the navigator was.
    fn starts_at_focus(&self, desk: &Desk, direction: ObjectMove) -> bool {
        matches!(direction, ObjectMove::Current) || self.object_of_navigator(desk).is_none()
    }

    // The object where the next move starts.
    fn navigated_object<'d>(
        &self,
        desk: &'d Desk,
        direction: ObjectMove,
    ) -> Option<ViewObject<'d>> {
        if !self.starts_at_focus(desk, direction) {
            return self.object_of_navigator(desk);
        }
        let mirror = desk.live.service_ref().mirror();
        let id = mirror.id_of(desk.bus.as_str(), desk.path.as_str())?;
        mirror.accessible_object(id).filter(safe_view)
    }

    // Leave the move on its way if the user is not any more in the focus where it started.
    pub(super) fn leave_old_move(&mut self, desk: &mut Desk) {
        let from = self.move_from;
        if from.is_some() && desk.focus_address() != from {
            self.cancel_object_move(desk);
            self.move_from = None;
        }
    }

    // Queries the bus only when the destination is not in the mirror.
    fn move_object(&mut self, desk: &mut Desk, direction: ObjectMove, cause: u32) -> Answer {
        let mirror = desk.live.service_ref().mirror();
        let current = self.navigated_object(desk, direction);
        if let Some(destination) = current
            .and_then(|view| direction.destination(mirror, view))
            .filter(|id| {
                mirror
                    .accessible_object(*id)
                    .is_some_and(|view| safe_view(&view))
            })
        {
            return self.present_object(desk, Some(destination), cause);
        }
        let query = current.and_then(|view| direction.query(mirror, view));
        if let Some(query) = query {
            return self.start_navigation_query(desk, query, cause);
        }
        self.present_object(desk, None, cause)
    }

    // Starts the query for the entry or for a single index.
    fn start_navigation_query(
        &mut self,
        desk: &mut Desk,
        query: DestinationQuery,
        cause: u32,
    ) -> Answer {
        let reference = |id| {
            desk.live
                .service_ref()
                .mirror()
                .reference(id)
                .map(|(bus, path)| (bus.to_owned(), path.to_owned()))
        };
        match query {
            DestinationQuery::Known(id) => {
                if let Some((bus, path)) = reference(id) {
                    return self.load_navigation_token(desk, bus, path, cause);
                }
            }
            DestinationQuery::Indexed { parent, index } => {
                if let Some((bus, path)) = reference(parent) {
                    let mut request = Box::new(RequestObjectChild::default());
                    let target = ReferenceObject {
                        sender: &bus,
                        path: &path,
                    };
                    if desk
                        .live
                        .service()
                        .start_object_child(&mut request, target, index)
                        .is_ok()
                    {
                        self.move_request = Some(PendingObjectMove::Child {
                            request,
                            bus,
                            cause,
                        });
                        return Answer::Nothing;
                    }
                }
            }
        }
        self.present_object(desk, None, cause)
    }

    // Gets the name and role only if the destination still lacks an entry.
    fn load_navigation_token(
        &mut self,
        desk: &mut Desk,
        bus: String,
        path: String,
        cause: u32,
    ) -> Answer {
        let mirror = desk.live.service_ref().mirror();
        let known = mirror.id_of(&bus, &path).filter(|id| {
            mirror
                .accessible_object(*id)
                .is_some_and(|view| safe_view(&view))
        });
        if known.is_some() {
            return self.present_object(desk, known, cause);
        }
        if let Ok(batch) = desk.live.service().start_batch_focus(&bus, &path) {
            self.move_request = Some(PendingObjectMove::Token {
                batch: Box::new(batch),
                bus,
                path,
                cause,
            });
            return Answer::Nothing;
        }
        self.present_object(desk, None, cause)
    }

    // Advances the current request without delaying keyboard capture.
    pub(super) fn advance_object_navigation(&mut self, desk: &mut Desk) -> Answer {
        let Some(mut pending) = self.move_request.take() else {
            return Answer::Nothing;
        };
        match &mut pending {
            PendingObjectMove::Child {
                request,
                bus,
                cause,
            } => {
                let mut path = TextFixed::<REFERENCE_BYTES>::new();
                let service = desk.live.service();
                match service.advance_object_child(request, bus, &mut path) {
                    Ok(Search::Found) => {
                        let (bus, path) = (std::mem::take(bus), path.as_str().to_owned());
                        return self.load_navigation_token(desk, bus, path, *cause);
                    }
                    Ok(Search::Pending) => {}
                    _ => return self.present_object(desk, None, *cause),
                }
            }
            PendingObjectMove::Token {
                batch,
                bus,
                path,
                cause,
            } => match desk.live.service().advance_batch_focus(batch) {
                Ok(StateBatchFocus::Completed(_)) => {
                    let item = desk.live.service_ref().mirror().id_of(bus, path);
                    return self.present_object(desk, item, *cause);
                }
                Ok(StateBatchFocus::InProgress) => {}
                Err(_) => return self.present_object(desk, None, *cause),
            },
            PendingObjectMove::Order {
                batch,
                direction,
                cause,
            } => {
                let state = desk.live.service().advance_batch_focus(batch);
                if !matches!(state, Ok(StateBatchFocus::InProgress)) {
                    return self.move_object(desk, *direction, *cause);
                }
            }
        }
        self.move_request = Some(pending);
        Answer::Nothing
    }

    // Discards the reply that a new shortcut would make obsolete.
    pub(in super::super) fn cancel_object_move(&mut self, desk: &mut Desk) {
        match self.move_request.take() {
            Some(PendingObjectMove::Child { mut request, .. }) => {
                desk.live.service().cancel_object_child(&mut request);
            }
            Some(
                PendingObjectMove::Token { mut batch, .. }
                | PendingObjectMove::Order { mut batch, .. },
            ) => {
                desk.live.service().cancel_batch_focus(&mut batch);
            }
            None => {}
        }
    }

    // Updates the review point only when there is a valid destination.
    fn present_object(&mut self, desk: &mut Desk, id: Option<ObjectId>, cause: u32) -> Answer {
        let mirror = desk.live.service_ref().mirror();
        let destination = id
            .and_then(|id| mirror.accessible_object(id))
            .filter(safe_view)
            .map(|view| simplify(mirror, view));
        let language = desk.language;
        desk.phrase.clear();
        if let Some(destination) = destination {
            self.cursor = Some(destination.id);
            let object = destination.as_domain();
            if let Some(name) = object.object_name.filter(|name| !name.trim().is_empty()) {
                let _ = write_reader_text(&mut desk.phrase, name, language);
                let _ = desk.phrase.write_str(", ");
            }
            if let Some(role) =
                text_data_for_role_in(language, PresentationData::Role(object.role), object.role)
            {
                let _ = write!(desk.phrase, "{role}");
            }
            self.forget_table_cell();
        } else {
            let _ = desk
                .phrase
                .write_str(object_navigation_unavailable(language));
        }
        Answer::Phrase(cause)
    }
}
