//! Finds the focused object of an application that never announced it.

use application_layer::queries::{FocusSearchQueries, QueryRefusal, Search};
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use accessible_mirror::can_request_children;
use domain::{ReferenceObject, State, StateSet, TextFixed, object_current};

use super::CAPACITY_REFERENCE;
use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual, method_of};
use super::object_child::{children_method, copy_children};
use crate::batch::Query;
use crate::service::ServiceMirror;
use crate::states::set_from_response;

const ROOT: &str = "/org/a11y/atspi/accessible/root";
const MAXIMUM_NODES: usize = 256;
/// Time that each answer gives for the next one, and the longest of a whole search.
const PATIENCE: Duration = Duration::from_secs(2);
const LONGEST_SEARCH: Duration = Duration::from_secs(6);

type Path = TextFixed<CAPACITY_REFERENCE>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Level {
    Application,
    Window,
    Content,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Focused,
    Descend,
    Skip,
}

impl Level {
    const fn below(self) -> Self {
        match self {
            Self::Application => Self::Window,
            Self::Window | Self::Content => Self::Content,
        }
    }

    // Enter only the active window and the content shown inside it.
    fn judge(self, states: StateSet) -> Verdict {
        let current = object_current(states);
        match self {
            Self::Content if current && states.includes(State::Focused) => Verdict::Focused,
            Self::Content if current && shows_children(states) => Verdict::Descend,
            Self::Window if current && states.includes(State::ActiveState) => Verdict::Descend,
            _ => Verdict::Skip,
        }
    }
}

// Whether an object shows children that can be read one by one. A table without an end gives none.
fn shows_children(states: StateSet) -> bool {
    states.includes(State::VisibleInScreen) && can_request_children(Some(states))
}

struct Node {
    path: Path,
    level: Level,
    /// Its states said that it is the active window.
    is_active: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    States,
    Children,
}

impl Node {
    // Tell whether the question is about the inside of the active window, where the focus has to be.
    fn is_inside(&self, step: Step) -> bool {
        match self.level {
            Level::Application => false,
            // only the active window is asked for its children
            Level::Window => step == Step::Children || self.is_active,
            Level::Content => true,
        }
    }
}

/// Reusable storage for one bounded search with a single request in flight.
pub struct RequestFocusSearch {
    request: RequestIndividual,
    bus: Path,
    current: Option<Node>,
    pending: Vec<Node>,
    children: Vec<Path>,
    step: Step,
    remaining: usize,
    /// The question had no room, so it is asked again.
    is_unsent: bool,
    /// A node inside the active window did not answer, and it is asked again at the end.
    has_retried: bool,
    /// A part of the active window will not be asked, so the focus may be there.
    is_incomplete: bool,
    deadline: Instant,
    limit: Instant,
}

impl Default for RequestFocusSearch {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestFocusSearch {
    /// Creates an idle search.
    #[must_use]
    pub fn new() -> Self {
        Self {
            request: RequestIndividual::new(),
            bus: Path::new(),
            current: None,
            pending: Vec::new(),
            children: Vec::new(),
            step: Step::Children,
            remaining: 0,
            is_unsent: false,
            has_retried: false,
            is_incomplete: false,
            deadline: Instant::now(),
            limit: Instant::now(),
        }
    }

    // Note that a node did not answer. The first one of the active window is asked again at the end.
    fn note_gap(&mut self, node: Node) {
        if !node.is_inside(self.step) {
            return;
        }
        if self.has_retried {
            self.is_incomplete = true;
        } else {
            self.has_retried = true;
            self.pending.insert(0, node);
        }
    }

    // What it means that the search ends here. The focus may be where nobody answered, or in a part of
    // the active window that was left without being asked.
    fn exhausted(&self) -> Search {
        let is_left = |node: &Node| node.is_inside(Step::States);
        if self.is_incomplete || self.pending.iter().any(is_left) {
            Search::Unavailable
        } else {
            Search::Nothing
        }
    }

    // Keep reading order: the first child leaves the stack first.
    fn push_children(&mut self, level: Level) {
        let children = self.children.iter().rev();
        self.pending.extend(
            children
                .filter(|path| !path.as_str().is_empty())
                .map(|path| Node {
                    path: *path,
                    level,
                    is_active: false,
                }),
        );
    }

    // Take the next node while the budget lasts.
    fn take_next(&mut self) -> Option<Node> {
        self.remaining = self.remaining.checked_sub(1)?;
        self.pending.pop()
    }
}

impl FocusSearchQueries for ServiceMirror {
    type Question = RequestFocusSearch;

    fn start_focus_search(
        &mut self,
        search: &mut RequestFocusSearch,
        bus: &str,
    ) -> Result<(), QueryRefusal> {
        self.cancel_focus_search(search);
        let mut path = Path::new();
        let _ = path.write_str(ROOT);
        search.bus.clear();
        let _ = search.bus.write_str(bus);
        search.remaining = MAXIMUM_NODES;
        (search.has_retried, search.is_incomplete) = (false, false);
        search.deadline = Instant::now() + PATIENCE;
        search.limit = Instant::now() + LONGEST_SEARCH;
        self.request_children(
            search,
            Node {
                path,
                level: Level::Application,
                is_active: false,
            },
        )
    }

    fn advance_focus_search(
        &mut self,
        search: &mut RequestFocusSearch,
        found: &mut TextFixed<CAPACITY_REFERENCE>,
    ) -> Result<Search, QueryRefusal> {
        while let Some(node) = search.current.take() {
            if Instant::now() > search.deadline {
                search.is_incomplete |= node.is_inside(search.step);
                let reply = search.exhausted();
                self.cancel_focus_search(search);
                return Ok(reply);
            }
            if let Some(reply) = self.follow_search_step(search, node, found)? {
                return Ok(reply);
            }
        }
        Ok(search.exhausted())
    }

    fn cancel_focus_search(&mut self, search: &mut RequestFocusSearch) {
        self.cancel_individual(&mut search.request);
        search.current = None;
        search.is_unsent = false;
        search.pending.clear();
    }
}

impl ServiceMirror {
    // Take the answer about a node, or ask again if the question had no room.
    fn follow_search_step(
        &mut self,
        search: &mut RequestFocusSearch,
        node: Node,
        found: &mut Path,
    ) -> Result<Option<Search>, QueryRefusal> {
        if search.is_unsent {
            self.send_search_step(search, node)?;
            return Ok(search.is_unsent.then_some(Search::Pending));
        }
        match search.step {
            Step::States => self.collect_states(search, node, found),
            Step::Children => self.collect_children(search, node),
        }
    }

    // Decide from fresh states whether to stop, enter or leave a branch.
    fn collect_states(
        &mut self,
        search: &mut RequestFocusSearch,
        node: Node,
        found: &mut Path,
    ) -> Result<Option<Search>, QueryRefusal> {
        let states = match self.advance_individual(&mut search.request, set_from_response)? {
            EndIndividual::InProgress => {
                search.current = Some(node);
                return Ok(Some(Search::Pending));
            }
            EndIndividual::Response(states) => states,
            EndIndividual::Unsuccessful => None,
        };
        let Some(states) = states else {
            search.note_gap(node);
            self.request_next(search)?;
            return Ok(None);
        };
        match node.level.judge(states) {
            Verdict::Focused => {
                *found = node.path;
                search.pending.clear();
                return Ok(Some(Search::Found));
            }
            Verdict::Descend => self.request_children(search, node)?,
            Verdict::Skip => self.request_next(search)?,
        }
        Ok(None)
    }

    // Queue the children of an accepted branch.
    fn collect_children(
        &mut self,
        search: &mut RequestFocusSearch,
        node: Node,
    ) -> Result<Option<Search>, QueryRefusal> {
        search.children.clear();
        // only the ones that can still be asked, which may be all of them
        search.children.resize(search.remaining, Path::new());
        let RequestFocusSearch {
            request,
            bus,
            children,
            ..
        } = search;
        let reply = self.advance_individual(request, |message| {
            copy_children(message, bus.as_str(), children)
        })?;
        if matches!(reply, EndIndividual::InProgress) {
            search.current = Some(node);
            return Ok(Some(Search::Pending));
        }
        if let EndIndividual::Response(Some(copied)) = reply {
            search.is_incomplete |= copied.lacks_place && node.is_inside(search.step);
            search.push_children(node.level.below());
        } else {
            search.note_gap(node);
        }
        self.request_next(search)?;
        Ok(None)
    }

    // Read the states of the next queued node.
    fn request_next(&mut self, search: &mut RequestFocusSearch) -> Result<(), QueryRefusal> {
        let Some(node) = search.take_next() else {
            return Ok(());
        };
        search.step = Step::States;
        self.send_search_step(search, node)
    }

    // Ask for the children of the node being entered.
    fn request_children(
        &mut self,
        search: &mut RequestFocusSearch,
        mut node: Node,
    ) -> Result<(), QueryRefusal> {
        // only the active window is asked for its children, and it may have to be asked again
        node.is_active = true;
        search.step = Step::Children;
        self.send_search_step(search, node)
    }

    // Ask what the step needs to know of a node. Without room for the question, it waits.
    fn send_search_step(
        &mut self,
        search: &mut RequestFocusSearch,
        node: Node,
    ) -> Result<(), QueryRefusal> {
        let source = ReferenceObject {
            sender: search.bus.as_str(),
            file_path: node.path.as_str(),
        };
        let method: MethodIndividual<'_> = match search.step {
            Step::States => method_of(Query::States),
            Step::Children => children_method(),
        };
        // the time is the one of the search, which an application that starts may need
        let timeout = super::PATIENT_TIMEOUT;
        let sent = self.send_individual_with_timeout(&mut search.request, source, method, timeout);
        search.is_unsent = matches!(sent, Err(QueryRefusal::NoRoom | QueryRefusal::Failed(_)));
        if !search.is_unsent {
            sent?;
            search.deadline = search.limit.min(Instant::now() + PATIENCE);
        }
        search.current = Some(node);
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use std::fmt::Write as _;

    use domain::{State, StateSet};

    use super::{Level, Node, Path, RequestFocusSearch, Step, Verdict};
    use application_layer::queries::Search;
    #[cfg(target_os = "linux")]
    use {
        crate::service::{AtspiServiceConfig, ServiceMirror},
        crate::session::{OptionsSession, SessionBus},
        crate::tests_common::private_bus::BusPrivate,
        accessible_mirror::LimitsMirror,
        std::time::Duration,
    };

    fn states(list: &[State]) -> StateSet {
        StateSet::from_bits(list.iter().fold(0, |bits, state| bits | 1 << *state as u64))
    }

    #[test]
    fn enters_only_the_active_window() {
        let inactive = states(&[State::VisibleInScreen, State::Focused]);
        assert_eq!(Level::Window.judge(inactive), Verdict::Skip);
        let active = states(&[State::ActiveState]);
        assert_eq!(Level::Window.judge(active), Verdict::Descend);
    }

    #[test]
    fn rejects_hidden_and_stale_content() {
        assert_eq!(Level::Content.judge(states(&[])), Verdict::Skip);
        let stale = states(&[State::Focused, State::Stale]);
        assert_eq!(Level::Content.judge(stale), Verdict::Skip);
        let field = states(&[State::Focused, State::VisibleInScreen]);
        assert_eq!(Level::Content.judge(field), Verdict::Focused);
        // a table of a hundred thousand rows would give them all
        let mut table = vec![State::VisibleInScreen, State::ManagesDescendants];
        assert_eq!(Level::Content.judge(states(&table)), Verdict::Skip);
        table.push(State::Focused);
        assert_eq!(Level::Content.judge(states(&table)), Verdict::Focused);
    }

    #[test]
    fn visits_children_in_reading_order_within_the_budget() {
        let mut search = RequestFocusSearch::new();
        for name in ["/a", "/b", "/c"] {
            let mut path = Path::new();
            let _ = path.write_str(name);
            search.children.push(path);
        }
        search.remaining = 2;
        search.push_children(Level::Content);
        let visited: Vec<String> = std::iter::from_fn(|| search.take_next())
            .map(|node| node.path.as_str().to_owned())
            .collect();
        assert_eq!(visited, ["/a", "/b"]);
    }

    fn node(level: Level) -> Node {
        Node {
            path: Path::new(),
            level,
            is_active: false,
        }
    }

    // What does not answer inside the active window is asked again, and then the focus is unknown.
    #[test]
    fn a_gap_in_the_active_window_leaves_the_focus_unknown() {
        let mut search = RequestFocusSearch::new();
        search.step = Step::States;
        search.note_gap(node(Level::Content));
        // without room to ask it again nobody knows either
        assert_eq!(search.exhausted(), Search::Unavailable);
        let again = search.pending.pop().unwrap();
        assert_eq!(search.exhausted(), Search::Nothing);
        search.note_gap(again);
        assert!(search.pending.is_empty());
        assert_eq!(search.exhausted(), Search::Unavailable);
    }

    // The active window told that it is, and it does not answer again. Nobody knows what it has.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_active_window_that_fails_twice_leaves_the_focus_unknown() {
        let (_bus, mut service) = service_with_application();
        for has_place in [true, false] {
            let mut search = RequestFocusSearch::new();
            search.bus.write_str(APPLICATION).unwrap();
            let mut window = node(Level::Window);
            window.path.write_str("/window").unwrap();
            // its states said that it is active, so its children are asked
            service.request_children(&mut search, window).unwrap();
            let window = search.current.take().unwrap();
            search.note_gap(window);
            search.step = Step::States;
            if has_place {
                let again = search.pending.pop().unwrap();
                search.note_gap(again);
            }
            assert_eq!(search.exhausted(), Search::Unavailable, "{has_place}");
        }
    }

    #[cfg(target_os = "linux")]
    const APPLICATION: &str = ":1.9999";

    // A service on a private bus that knows one application.
    #[cfg(target_os = "linux")]
    fn service_with_application() -> (BusPrivate, ServiceMirror) {
        let bus = BusPrivate::new();
        let timeout = Duration::from_secs(5);
        let session =
            SessionBus::open_with(&bus.direction_value, timeout, OptionsSession::bus(), |_| {})
                .unwrap();
        let mut service = ServiceMirror::new(
            session,
            bus.direction_value.clone(),
            LimitsMirror::default(),
            AtspiServiceConfig::with_environment(Some("1")),
        )
        .unwrap();
        service.mirror.register_application(APPLICATION).unwrap();
        (bus, service)
    }

    // Another window that does not answer says nothing of the active one, before it or after it.
    #[test]
    fn another_window_does_not_make_the_focus_unknown() {
        let mut search = RequestFocusSearch::new();
        search.step = Step::States;
        for _ in 0..2 {
            search.note_gap(node(Level::Window));
        }
        search.pending.push(node(Level::Window));
        assert_eq!(search.exhausted(), Search::Nothing);
        // but the active one is asked for its children
        search.step = Step::Children;
        search.note_gap(node(Level::Window));
        assert!(search.has_retried);
    }
}
