//! Completes the objects that the browser cache has not yet published.

use std::collections::{HashSet, VecDeque};
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use accessible_mirror::{
    Mirror, navigation_target::web_document, option_flags, page_order::is_inside,
};
use domain::{ObjectId, ReferenceObject, TextFixed, object_current};

mod indexed;
use super::super::individual_query::{EndIndividual, RequestIndividual};
use super::super::object_child::{children_method, copy_children};
use super::super::{BatchFocus, CAPACITY_REFERENCE};
use crate::service::ServiceMirror;
use application_layer::queries::{CardQueries, StateBatchFocus};

const MAXIMUM_DOCUMENT_NODES: usize = 64;
const MAXIMUM_FRAME_NODES: usize = 128;
const DISCOVERY_TIMEOUT: Duration = Duration::from_millis(400);
const BACKGROUND_DISCOVERY_TIMEOUT: Duration = Duration::from_secs(60);
// A browser needs longer than an ordinary query to list thousands of children.
const WIDE_REPLY_TIMEOUT: Duration = Duration::from_secs(5);
pub(in super::super) const CHILDREN_PER_GROUP: u32 = 64;
const DIRECT_CHILDREN: u32 = 512;
const DISCOVERY_SLICE: Duration = Duration::from_micros(500);

type Path = TextFixed<CAPACITY_REFERENCE>;

// Track the next provider operation.
enum Step {
    Next,
    Metadata,
    Children,
    Child(i32),
    WaitingForProvider,
}

// Keep interactive and background discovery on their own deadlines.
#[derive(Clone, Copy)]
enum DiscoveryPriority {
    Interactive,
    Background,
}

// Keep summaries local and let flat review enter embedded documents.
#[derive(Clone, Copy)]
pub(in super::super) enum DiscoveryScope {
    Document,
    DocumentWithFrames,
}

// Keeps a bounded traversal and only one query of each type.
pub(in super::super) struct DocumentDiscovery {
    pending: VecDeque<Path>,
    seen: HashSet<Box<str>>,
    paths: Vec<Path>,
    children: RequestIndividual,
    children_revision: Option<u64>,
    pub(in super::super) first_child: i32,
    child_retries: u8,
    resume_at: Instant,
    /// Whether the group of a wide document was read to its end.
    pub(in super::super) is_group_read: bool,
    /// Whether some child of that group could not be read.
    pub(in super::super) has_gap: bool,
    metadata: Box<BatchFocus>,
    current_path: Path,
    scope: DiscoveryScope,
    priority: DiscoveryPriority,
    step: Step,
    deadline: Instant,
    node_limit: usize,
    pub(in super::super) partial: bool,
}

impl DocumentDiscovery {
    // Count an object as visited, for the tests of what reads them.
    #[cfg(test)]
    pub(super) fn note_seen(&mut self, path: &str) {
        self.seen.insert(path.into());
    }

    // Expose the references seen in this document traversal.
    pub(super) fn paths(&self) -> impl Iterator<Item = &str> {
        self.seen.iter().map(AsRef::as_ref)
    }

    // Allow room for viewer controls around a nested document.
    pub(super) fn new(path: &str, scope: DiscoveryScope) -> Option<Self> {
        let node_limit = match scope {
            DiscoveryScope::Document => MAXIMUM_DOCUMENT_NODES,
            DiscoveryScope::DocumentWithFrames => MAXIMUM_FRAME_NODES,
        };
        Self::with_priority(path, scope, node_limit, DiscoveryPriority::Interactive)
    }

    // Allow the background traversal to use the mirror's available slots.
    pub(in super::super) fn background(
        path: &str,
        scope: DiscoveryScope,
        node_limit: usize,
    ) -> Option<Self> {
        Self::with_priority(path, scope, node_limit, DiscoveryPriority::Background)
    }

    // Start traversal with limits appropriate to the consumer.
    fn with_priority(
        path: &str,
        scope: DiscoveryScope,
        node_limit: usize,
        priority: DiscoveryPriority,
    ) -> Option<Self> {
        let mut root = Path::new();
        root.write_str(path).ok()?;
        if root.trimmed() {
            return None;
        }
        let timeout = match priority {
            DiscoveryPriority::Interactive => DISCOVERY_TIMEOUT,
            DiscoveryPriority::Background => BACKGROUND_DISCOVERY_TIMEOUT,
        };
        Some(Self {
            pending: VecDeque::from([root]),
            seen: HashSet::from([path.into()]),
            paths: Vec::new(),
            children: RequestIndividual::new(),
            children_revision: None,
            first_child: 0,
            child_retries: 0,
            resume_at: Instant::now(),
            is_group_read: false,
            has_gap: false,
            metadata: Box::new(BatchFocus::new()),
            current_path: Path::new(),
            scope,
            priority,
            step: Step::Next,
            deadline: Instant::now() + timeout,
            node_limit,
            partial: false,
        })
    }

    // Adds each reference once and keeps the traversal bound.
    fn enqueue(&mut self, path: &Path) {
        if self.seen.contains(path.as_str()) {
            return;
        }
        if self.seen.len() == self.node_limit {
            self.partial = true;
            return;
        }
        self.seen.insert(path.as_str().into());
        self.pending.push_back(*path);
    }

    // Updates the mirror until the deadline or the next pending reply.
    pub(in super::super) fn advance(
        &mut self,
        service: &mut ServiceMirror,
        sender: &str,
        root: ObjectId,
    ) -> bool {
        let slice = Instant::now() + DISCOVERY_SLICE;
        while Instant::now() < self.deadline.min(slice) {
            match self.step {
                Step::Next => {
                    let Some(path) = self.pending.pop_front() else {
                        return true;
                    };
                    self.start_node(service, sender, &path);
                }
                Step::Metadata => {
                    if !self.accept_metadata(service, sender, root) {
                        return false;
                    }
                }
                Step::Children | Step::Child(_) => {
                    if !self.accept_children(service, sender, root) {
                        return false;
                    }
                }
                Step::WaitingForProvider => {
                    if service.omitted_item(sender) || Instant::now() < self.resume_at {
                        return false;
                    }
                    self.step = Step::Next;
                }
            }
        }
        if Instant::now() >= self.deadline {
            self.partial = true;
            self.cancel(service);
            return true;
        }
        false
    }

    // Ask for the data of the next node.
    fn start_node(&mut self, service: &mut ServiceMirror, sender: &str, path: &Path) {
        if service
            .restart_batch_focus(&mut self.metadata, sender, path.as_str())
            .is_ok()
        {
            self.current_path = *path;
            self.step = Step::Metadata;
        } else {
            self.partial = true;
        }
    }

    // Requests children only when the provider has confirmed a document node.
    fn accept_metadata(
        &mut self,
        service: &mut ServiceMirror,
        sender: &str,
        root: ObjectId,
    ) -> bool {
        match service.advance_batch_focus(&mut self.metadata) {
            Ok(StateBatchFocus::InProgress) => return false,
            Ok(StateBatchFocus::Completed(outcome))
                if outcome.deadline_elapsed
                    && matches!(self.priority, DiscoveryPriority::Background) =>
            {
                // Retry this node once the provider is available.
                self.pending.push_front(self.current_path);
                self.step = Step::WaitingForProvider;
                return false;
            }
            Ok(StateBatchFocus::Completed(_)) => {}
            Err(_) => self.partial = true,
        }
        self.step = Step::Next;
        let reference = ReferenceObject {
            sender,
            path: self.current_path.as_str(),
        };
        match can_visit(service, reference, root, self.scope) {
            Some(true) => self.request_children(service, sender, root),
            Some(false) => {}
            None => self.partial = true,
        }
        true
    }

    // Avoid bulk replies for roots wider than the mirror budget.
    fn request_children(&mut self, service: &mut ServiceMirror, sender: &str, root: ObjectId) {
        let mirror = service.mirror();
        if mirror.id_of(sender, self.current_path.as_str()) == Some(root) && wide_root(mirror, root)
        {
            self.partial = true;
            self.children_revision = mirror.collection_revision(root);
            self.request_indexed_child(service, sender, root, self.first_child);
            return;
        }
        let count = mirror
            .id_of(sender, self.current_path.as_str())
            .and_then(|id| mirror.accessible_object(id))
            .and_then(|view| view.amount_children);
        let wide = count.is_some_and(|count| count > DIRECT_CHILDREN);
        self.children.expect_wide_reply(wide);
        let timeout = self.child_request_timeout(service, sender, wide);
        let reference = ReferenceObject {
            sender,
            path: self.current_path.as_str(),
        };
        if service
            .send_individual_with_timeout(&mut self.children, reference, children_method(), timeout)
            .is_ok()
        {
            self.step = Step::Children;
            self.children_revision = service.mirror().collection_revision(root);
        } else {
            self.partial = true;
        }
    }

    // Give background child queries the full batch timeout, or longer for a wide parent.
    fn child_request_timeout(&self, service: &ServiceMirror, sender: &str, wide: bool) -> Duration {
        match self.priority {
            DiscoveryPriority::Background if wide => WIDE_REPLY_TIMEOUT,
            DiscoveryPriority::Interactive => service.timeout_of_next_batch(sender),
            DiscoveryPriority::Background => service.configuration.timeout_batch,
        }
    }

    // Keep child references and refresh the order when the reply is complete.
    fn accept_children(
        &mut self,
        service: &mut ServiceMirror,
        sender: &str,
        root: ObjectId,
    ) -> bool {
        if let Step::Child(index) = self.step {
            return self.accept_indexed_child(service, sender, root, index);
        }
        self.resize_child_buffer(service, sender);
        let paths = &mut self.paths;
        let outcome = service.advance_individual(&mut self.children, |message| {
            paths.fill(Path::new());
            copy_children(message, sender, paths)
        });
        self.step = Step::Next;
        let incomplete = match outcome {
            Ok(EndIndividual::InProgress) => {
                self.step = Step::Children;
                return false;
            }
            Ok(EndIndividual::Response(Some(copied))) => !copied.is_whole(),
            _ => {
                self.partial = true;
                return true;
            }
        };
        self.partial |= incomplete;
        if !incomplete
            && self.children_revision == service.mirror().collection_revision(root)
            && let Some(parent) = service.mirror().id_of(sender, self.current_path.as_str())
        {
            let paths = paths
                .iter()
                .take_while(|path| !path.is_empty())
                .map(Path::as_str);
            service.mirror.remember_child_order(parent, paths);
        }
        for index in 0..self.paths.len() {
            let path = self.paths[index];
            if path.is_empty() {
                break;
            }
            self.enqueue(&path);
        }
        true
    }

    // Size the reply buffer from the known child count.
    fn resize_child_buffer(&mut self, service: &ServiceMirror, sender: &str) {
        let mirror = service.mirror();
        let count = mirror
            .id_of(sender, self.current_path.as_str())
            .and_then(|parent| mirror.accessible_object(parent))
            .and_then(|parent| parent.amount_children)
            .map_or(self.node_limit, |count| count as usize);
        self.paths.resize(count.min(self.node_limit), Path::new());
    }

    // Frees the queries when closing the review ahead of time.
    pub(in super::super) fn cancel(&mut self, service: &mut ServiceMirror) {
        service.cancel_batch_focus(&mut self.metadata);
        service.cancel_individual(&mut self.children);
    }
}

// Leave room for each child's text node in the application mirror.
pub(in super::super) fn wide_root(mirror: &Mirror, root: ObjectId) -> bool {
    mirror
        .accessible_object(root)
        .and_then(|view| view.amount_children)
        .is_some_and(|count| count as usize > mirror.limits().objects_per_application / 2)
}

// Follow only public children within the requested document scope.
fn can_visit(
    service: &ServiceMirror,
    reference: ReferenceObject<'_>,
    root: ObjectId,
    scope: DiscoveryScope,
) -> Option<bool> {
    let mirror = service.mirror();
    let id = mirror.id_of(reference.sender, reference.path)?;
    let view = mirror.accessible_object(id)?;
    if view.obsolete(option_flags::OBSOLETE_ROLE | option_flags::OBSOLETE_STATES) {
        return None;
    }
    Some(
        !view.role.is_private()
            && !view.defunct()
            && object_current(view.states)
            && view.amount_children != Some(0)
            && mirror.can_query_children(id)
            && match scope {
                DiscoveryScope::Document => web_document(mirror, id) == Some(root),
                DiscoveryScope::DocumentWithFrames => is_inside(mirror, id, root),
            },
    )
}
