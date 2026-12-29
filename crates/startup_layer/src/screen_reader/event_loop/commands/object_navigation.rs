//! Walks the accessible tree without moving the application's focus.

mod activation;
mod table;
mod tree;

use self::activation::ObjectActivation;
use self::table::TableNavigation;

use std::error::Error;
use std::fmt::Write as _;

use domain::{ObjectId, PresentationData, ReaderCommand, Role, TextFixed};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::{
    Mirror, ViewObject, sibling_next, sibling_previous, table::option_flags,
};
use infrastructure_atspi::service::{
    BatchFocus, ObjectChildReply, RequestObjectChild, StateBatchFocus,
};
use messages::screen_reader::object_navigation_unavailable;
use messages::{text_data_for_role_in, write_reader_text};

use super::super::ReaderLoop;

const REFERENCE_BYTES: usize = 256;

#[derive(Default)]
pub(super) struct NavigationState {
    cursor: Option<ObjectId>,
    move_request: Option<PendingObjectMove>,
    activation: Option<Box<ObjectActivation>>,
    table: TableNavigation,
}

#[derive(Clone, Copy)]
pub(super) enum ObjectMove {
    Current,
    Parent,
    FirstChild,
    Previous,
    Next,
}

#[derive(Clone, Copy)]
enum DestinationQuery {
    Known(ObjectId),
    Indexed { parent: ObjectId, index: i32 },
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

impl ObjectMove {
    // Selects the tree relation that corresponds to each shortcut.
    pub(super) fn from_command(command: ReaderCommand) -> Option<Self> {
        Some(match command {
            ReaderCommand::ReadTheObjectCurrent => Self::Current,
            ReaderCommand::RaiseToTheParent => Self::Parent,
            ReaderCommand::LowerToTheFirstChild => Self::FirstChild,
            ReaderCommand::SiblingPrevious => Self::Previous,
            ReaderCommand::SiblingNext => Self::Next,
            _ => return None,
        })
    }

    // Returns the destination if its relation and position are still current.
    fn destination(self, mirror: &Mirror, current: ViewObject<'_>) -> Option<ObjectId> {
        match self {
            Self::Current => Some(current.id),
            Self::Parent => tree::parent(mirror, current),
            Self::FirstChild => first_child(mirror, current),
            Self::Previous => sibling_previous(mirror, tree::sibling_anchor(mirror, current).id),
            Self::Next => sibling_next(mirror, tree::sibling_anchor(mirror, current).id),
        }
    }

    // Determines which data is missing without requesting whole child lists.
    fn query(self, mirror: &Mirror, current: ViewObject<'_>) -> Option<DestinationQuery> {
        let object = current.as_domain();
        match self {
            Self::Current => None,
            Self::Parent => tree::parent(mirror, current).map(DestinationQuery::Known),
            Self::FirstChild => indexed_query(mirror, object.id, 0),
            Self::Previous | Self::Next => {
                let object = tree::sibling_anchor(mirror, current).as_domain();
                let parent = object.parent_node?;
                let original = i32::try_from(object.index_in_parent?).ok()?;
                let difference = if matches!(self, Self::Previous) {
                    -1
                } else {
                    1
                };
                indexed_query(mirror, parent, original.checked_add(difference)?)
            }
        }
    }
}

// Limits the request to a possible index of the parent.
fn indexed_query(mirror: &Mirror, parent: ObjectId, index: i32) -> Option<DestinationQuery> {
    let unsigned_index = u32::try_from(index).ok()?;
    let view = mirror.accessible_object(parent)?;
    let children = view
        .amount_children
        .filter(|_| !view.obsolete(option_flags::OBSOLETE_CHILDREN));
    if !mirror.can_query_children(parent) || children.is_some_and(|count| unsigned_index >= count) {
        return None;
    }
    Some(DestinationQuery::Indexed { parent, index })
}

// Accepts only the child with index zero and without duplicates.
fn first_child(mirror: &Mirror, parent: ViewObject<'_>) -> Option<ObjectId> {
    let mut candidates = mirror.objects_of(parent.application_layer).filter(|view| {
        let object = view.as_domain();
        object.parent_node == Some(parent.id) && object.index_in_parent == Some(0)
    });
    let item = candidates.next()?;
    (candidates.next().is_none() && safe_view(&item)).then_some(item.id)
}

// Excludes destinations that have already lost their entry or role.
fn safe_view(view: &ViewObject<'_>) -> bool {
    !view.defunct() && view.as_domain().role != Role::Invalid
}

impl ReaderLoop {
    // Discards identifiers that belonged to the previous connection.
    pub(in super::super) fn discard_object_navigation(&mut self) {
        self.cancel_object_move();
        self.discard_object_activation();
        self.cancel_table_navigation();
        self.forget_table_cell();
        self.forget_fixed_headers();
        self.commands.navigation.cursor = None;
    }

    // Move at once, or after learning the place of an object whose siblings have changed.
    pub(super) fn navigate_object(&mut self, direction: ObjectMove) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        let mirror = self.live.service_ref().mirror();
        let misplaced = self
            .navigated_object(direction)
            .filter(|_| matches!(direction, ObjectMove::Previous | ObjectMove::Next))
            .map(|view| tree::sibling_anchor(mirror, view))
            .filter(|view| view.obsolete(option_flags::OBSOLETE_INDEX))
            .and_then(|view| mirror.reference(view.id))
            .map(|(bus, path)| (bus.to_owned(), path.to_owned()));
        if let Some((bus, path)) = misplaced
            && let Ok(batch) = self.live.service().start_batch_focus(&bus, &path)
        {
            self.commands.navigation.move_request = Some(PendingObjectMove::Order {
                batch: Box::new(batch),
                direction,
                cause,
            });
            return Ok(());
        }
        self.move_object(direction, cause)
    }

    // The object where the next move starts.
    fn navigated_object(&self, direction: ObjectMove) -> Option<ViewObject<'_>> {
        let mirror = self.live.service_ref().mirror();
        let focused = || {
            let id = mirror.id_of(self.bus.as_str(), self.file_path.as_str())?;
            mirror.accessible_object(id).filter(safe_view)
        };
        if matches!(direction, ObjectMove::Current) {
            focused()
        } else {
            self.commands
                .navigation
                .cursor
                .and_then(|id| mirror.accessible_object(id))
                .filter(safe_view)
                .or_else(focused)
        }
    }

    // Queries the bus only when the destination is not in the mirror.
    fn move_object(&mut self, direction: ObjectMove, cause: u32) -> Result<(), Box<dyn Error>> {
        let mirror = self.live.service_ref().mirror();
        let current = self.navigated_object(direction);
        if let Some(destination) = current
            .and_then(|view| direction.destination(mirror, view))
            .filter(|id| {
                mirror
                    .accessible_object(*id)
                    .is_some_and(|view| safe_view(&view))
            })
        {
            return self.present_object(Some(destination), cause);
        }
        let query = current.and_then(|view| direction.query(mirror, view));
        if let Some(query) = query {
            return self.start_navigation_query(query, cause);
        }
        self.present_object(None, cause)
    }

    // Starts the query for the entry or for a single index.
    fn start_navigation_query(
        &mut self,
        query: DestinationQuery,
        cause: u32,
    ) -> Result<(), Box<dyn Error>> {
        let reference = |id| {
            self.live
                .service_ref()
                .mirror()
                .reference(id)
                .map(|(bus, path)| (bus.to_owned(), path.to_owned()))
        };
        match query {
            DestinationQuery::Known(id) => {
                if let Some((bus, path)) = reference(id) {
                    return self.load_navigation_token(bus, path, cause);
                }
            }
            DestinationQuery::Indexed { parent, index } => {
                if let Some((bus, path)) = reference(parent) {
                    let mut request = Box::new(RequestObjectChild::new());
                    let target = ReferenceObject {
                        sender: &bus,
                        file_path: &path,
                    };
                    if self
                        .live
                        .service()
                        .start_object_child(&mut request, target, index)
                        .is_ok()
                    {
                        self.commands.navigation.move_request = Some(PendingObjectMove::Child {
                            request,
                            bus,
                            cause,
                        });
                        return Ok(());
                    }
                }
            }
        }
        self.present_object(None, cause)
    }

    // Gets the name and role only if the destination still lacks an entry.
    fn load_navigation_token(
        &mut self,
        bus: String,
        path: String,
        cause: u32,
    ) -> Result<(), Box<dyn Error>> {
        let mirror = self.live.service_ref().mirror();
        let known = mirror.id_of(&bus, &path).filter(|id| {
            mirror
                .accessible_object(*id)
                .is_some_and(|view| safe_view(&view))
        });
        if known.is_some() {
            return self.present_object(known, cause);
        }
        if let Ok(batch) = self.live.service().start_batch_focus(&bus, &path) {
            self.commands.navigation.move_request = Some(PendingObjectMove::Token {
                batch: Box::new(batch),
                bus,
                path,
                cause,
            });
            return Ok(());
        }
        self.present_object(None, cause)
    }

    // Advances the current request without delaying keyboard capture.
    pub(super) fn advance_object_navigation(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(mut pending) = self.commands.navigation.move_request.take() else {
            return Ok(());
        };
        match &mut pending {
            PendingObjectMove::Child {
                request,
                bus,
                cause,
            } => {
                let mut path = TextFixed::<REFERENCE_BYTES>::new();
                let service = self.live.service();
                match service.advance_object_child(request, bus, &mut path) {
                    Ok(ObjectChildReply::Found) => {
                        let (bus, path) = (std::mem::take(bus), path.as_str().to_owned());
                        return self.load_navigation_token(bus, path, *cause);
                    }
                    Ok(ObjectChildReply::Pending) => {}
                    _ => return self.present_object(None, *cause),
                }
            }
            PendingObjectMove::Token {
                batch,
                bus,
                path,
                cause,
            } => match self.live.service().advance_batch_focus(batch) {
                Ok(StateBatchFocus::Completed(_)) => {
                    let item = self.live.service_ref().mirror().id_of(bus, path);
                    return self.present_object(item, *cause);
                }
                Ok(StateBatchFocus::InProgress) => {}
                Err(_) => return self.present_object(None, *cause),
            },
            PendingObjectMove::Order {
                batch,
                direction,
                cause,
            } => {
                let state = self.live.service().advance_batch_focus(batch);
                if !matches!(state, Ok(StateBatchFocus::InProgress)) {
                    return self.move_object(*direction, *cause);
                }
            }
        }
        self.commands.navigation.move_request = Some(pending);
        Ok(())
    }

    // Discards the reply that a new shortcut would make obsolete.
    pub(in super::super) fn cancel_object_move(&mut self) {
        match self.commands.navigation.move_request.take() {
            Some(PendingObjectMove::Child { mut request, .. }) => {
                self.live.service().cancel_object_child(&mut request);
            }
            Some(
                PendingObjectMove::Token { mut batch, .. }
                | PendingObjectMove::Order { mut batch, .. },
            ) => {
                self.live.service().cancel_batch_focus(&mut batch);
            }
            None => {}
        }
    }

    // Updates the review point only when there is a valid destination.
    fn present_object(&mut self, id: Option<ObjectId>, cause: u32) -> Result<(), Box<dyn Error>> {
        let mirror = self.live.service_ref().mirror();
        let destination = id
            .and_then(|id| mirror.accessible_object(id))
            .filter(safe_view)
            .map(|view| tree::simplify(mirror, view));
        let language = self.voice.language();
        self.phrase.clear();
        if let Some(destination) = destination {
            self.commands.navigation.cursor = Some(destination.id);
            let object = destination.as_domain();
            if let Some(name) = object.object_name.filter(|name| !name.trim().is_empty()) {
                let _ = write_reader_text(&mut self.phrase, name, language);
                let _ = self.phrase.write_str(", ");
            }
            if let Some(role) =
                text_data_for_role_in(language, PresentationData::Role(object.role), object.role)
            {
                let _ = write!(self.phrase, "{role}");
            }
            self.forget_table_cell();
        } else {
            let _ = self
                .phrase
                .write_str(object_navigation_unavailable(language));
        }
        self.say_response_command(cause)
    }
}
