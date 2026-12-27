//! Finds the focused object of an application that never announced it.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use domain::{State, StateSet, TextFixed, object_current};

use super::CAPACITY_REFERENCE;
use super::individual_query::{EndIndividual, RequestIndividual};
use super::object_child::{children_method, copy_children};
use crate::batch::Query;
use crate::input_event::ReferenceObject;
use crate::service::{ErrorService, ServiceMirror};
use crate::states::set_from_response;

const ROOT: &str = "/org/a11y/atspi/accessible/root";
const MAXIMUM_NODES: usize = 256;
const MAXIMUM_CHILDREN: usize = 64;
const SEARCH_TIMEOUT: Duration = Duration::from_secs(2);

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
            Self::Content if current && states.includes(State::VisibleInScreen) => Verdict::Descend,
            Self::Window if current && states.includes(State::ActiveState) => Verdict::Descend,
            _ => Verdict::Skip,
        }
    }
}

struct Node {
    path: Path,
    level: Level,
}

enum Step {
    States,
    Children,
}

/// Progress of a focus search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusSearchReply {
    Pending,
    Found,
    Exhausted,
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
    deadline: Instant,
}

impl RequestFocusSearch {
    /// Creates an idle search.
    #[must_use]
    pub fn new_item() -> Self {
        Self {
            request: RequestIndividual::new_item(),
            bus: Path::new_item(),
            current: None,
            pending: Vec::new(),
            children: Vec::new(),
            step: Step::Children,
            remaining: 0,
            deadline: Instant::now(),
        }
    }

    // Keep reading order: the first child leaves the stack first.
    fn push_children(&mut self, level: Level) {
        let children = self.children.iter().rev();
        self.pending.extend(
            children
                .filter(|path| !path.as_str().is_empty())
                .map(|path| Node { path: *path, level }),
        );
    }

    // Take the next node while the budget lasts.
    fn take_next(&mut self) -> Option<Node> {
        self.remaining = self.remaining.checked_sub(1)?;
        self.pending.pop()
    }
}

impl ServiceMirror {
    /// Starts at the application root and replaces any earlier search.
    ///
    /// # Errors
    /// The application left or its connection refused the request.
    pub fn start_focus_search(
        &mut self,
        search: &mut RequestFocusSearch,
        bus: &str,
    ) -> Result<(), ErrorService> {
        self.cancel_focus_search(search);
        let mut path = Path::new_item();
        let _ = path.write_str(ROOT);
        search.bus.clear();
        let _ = search.bus.write_str(bus);
        search.remaining = MAXIMUM_NODES;
        search.deadline = Instant::now() + SEARCH_TIMEOUT;
        self.request_children(
            search,
            Node {
                path,
                level: Level::Application,
            },
        )
    }

    /// Advances without waiting and copies the reference once it is found.
    ///
    /// # Errors
    /// The connection closed during the search.
    pub fn advance_focus_search(
        &mut self,
        search: &mut RequestFocusSearch,
        found: &mut TextFixed<CAPACITY_REFERENCE>,
    ) -> Result<FocusSearchReply, ErrorService> {
        while let Some(node) = search.current.take() {
            if Instant::now() > search.deadline {
                self.cancel_focus_search(search);
                break;
            }
            let answered = match search.step {
                Step::States => self.collect_states(search, node, found)?,
                Step::Children => self.collect_children(search, node)?,
            };
            if let Some(reply) = answered {
                return Ok(reply);
            }
        }
        Ok(FocusSearchReply::Exhausted)
    }

    /// Cancels the request in flight and forgets the pending nodes.
    pub fn cancel_focus_search(&mut self, search: &mut RequestFocusSearch) {
        self.cancel_individual(&mut search.request);
        search.current = None;
        search.pending.clear();
    }

    // Decide from fresh states whether to stop, enter or leave a branch.
    fn collect_states(
        &mut self,
        search: &mut RequestFocusSearch,
        node: Node,
        found: &mut Path,
    ) -> Result<Option<FocusSearchReply>, ErrorService> {
        let states = match self.advance_individual(&mut search.request, set_from_response)? {
            EndIndividual::InProgress => {
                search.current = Some(node);
                return Ok(Some(FocusSearchReply::Pending));
            }
            EndIndividual::Response(states) => states,
            EndIndividual::Unsuccessful => None,
        };
        match states.map_or(Verdict::Skip, |states| node.level.judge(states)) {
            Verdict::Focused => {
                *found = node.path;
                search.pending.clear();
                return Ok(Some(FocusSearchReply::Found));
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
    ) -> Result<Option<FocusSearchReply>, ErrorService> {
        search.children.clear();
        search.children.resize(MAXIMUM_CHILDREN, Path::new_item());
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
            return Ok(Some(FocusSearchReply::Pending));
        }
        search.push_children(node.level.below());
        self.request_next(search)?;
        Ok(None)
    }

    // Read the states of the next queued node.
    fn request_next(&mut self, search: &mut RequestFocusSearch) -> Result<(), ErrorService> {
        let Some(node) = search.take_next() else {
            return Ok(());
        };
        self.start_individual(
            &mut search.request,
            search.bus.as_str(),
            node.path.as_str(),
            Query::States,
        )?;
        search.step = Step::States;
        search.current = Some(node);
        Ok(())
    }

    // Ask for the children of the node being entered.
    fn request_children(
        &mut self,
        search: &mut RequestFocusSearch,
        node: Node,
    ) -> Result<(), ErrorService> {
        let parent = ReferenceObject {
            sender: search.bus.as_str(),
            file_path: node.path.as_str(),
        };
        self.send_individual(&mut search.request, parent, children_method())?;
        search.step = Step::Children;
        search.current = Some(node);
        Ok(())
    }
}

#[cfg(test)]
mod test_suite {
    use std::fmt::Write as _;

    use domain::{State, StateSet};

    use super::{Level, Path, RequestFocusSearch, Verdict};

    fn states(list: &[State]) -> StateSet {
        StateSet::desde_bits(list.iter().fold(0, |bits, state| bits | 1 << *state as u64))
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
    }

    #[test]
    fn visits_children_in_reading_order_within_the_budget() {
        let mut search = RequestFocusSearch::new_item();
        for name in ["/a", "/b", "/c"] {
            let mut path = Path::new_item();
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
}
