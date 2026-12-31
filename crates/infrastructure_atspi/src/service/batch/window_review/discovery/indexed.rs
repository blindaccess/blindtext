//! Retrieve wide document roots in bounded groups.

use std::time::{Duration, Instant};

use domain::ObjectId;

use super::super::super::hyperlink::read_path;
use super::super::super::object_child::{child_method, names_object};
use super::{
    CHILDREN_PER_GROUP, DiscoveryPriority, DocumentDiscovery, EndIndividual, Path, ReferenceObject,
    ServiceMirror, Step,
};

// A busy browser may miss several limits in a row.
const MAXIMUM_CHILD_RETRIES: u8 = 8;
// An answer that cannot be used is seldom better the next time.
const UNUSABLE_RETRIES: u8 = 2;
// The pause before asking again, which doubles each time.
const FIRST_PAUSE: Duration = Duration::from_millis(10);

/// What to do after the answer about one child of a wide root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChildAnswer {
    Keep,
    /// The root has no more children.
    End,
    Retry,
    /// The rest of the group does not wait for a child that cannot be read.
    Skip,
}

// Read an answer: whether it has a child, or nothing if it cannot be used.
fn judge(
    answer: Option<bool>,
    (index, count): (i32, Option<i32>),
    (retries, waits): (u8, bool),
) -> ChildAnswer {
    match answer {
        Some(true) => ChildAnswer::Keep,
        Some(false) if count.is_none_or(|count| index >= count) => ChildAnswer::End,
        _ if waits && retries < UNUSABLE_RETRIES => ChildAnswer::Retry,
        _ => ChildAnswer::Skip,
    }
}

// How many children the root has, if the mirror knows.
fn child_count(service: &ServiceMirror, root: ObjectId) -> Option<i32> {
    let view = service.mirror().accessible_object(root)?;
    i32::try_from(view.amount_children?).ok()
}

impl DocumentDiscovery {
    // Stop at the group boundary.
    pub(super) fn request_indexed_child(
        &mut self,
        service: &mut ServiceMirror,
        sender: &str,
        root: ObjectId,
        index: i32,
    ) {
        if service.mirror().collection_revision(root) != self.children_revision {
            return;
        }
        let Ok(position) = u32::try_from(index) else {
            return;
        };
        if position.is_multiple_of(CHILDREN_PER_GROUP) && index != self.first_child {
            self.is_group_read = true;
            return;
        }
        let parent = ReferenceObject {
            sender,
            path: self.current_path.as_str(),
        };
        let timeout = self.child_request_timeout(service, sender, true);
        if service
            .send_individual_with_timeout(&mut self.children, parent, child_method(index), timeout)
            .is_ok()
        {
            self.step = Step::Child(index);
        } else {
            self.come_back_to(index);
        }
    }

    // Resume the group at this child once the provider is available, a limited number of times.
    fn come_back_to(&mut self, index: i32) {
        self.step = Step::Next;
        if matches!(self.priority, DiscoveryPriority::Background)
            && self.child_retries < MAXIMUM_CHILD_RETRIES
        {
            self.resume_at = Instant::now() + FIRST_PAUSE * (1 << self.child_retries);
            self.child_retries += 1;
            self.first_child = index;
            self.pending.push_front(self.current_path);
            self.step = Step::WaitingForProvider;
        }
    }

    // The application may go on, and this child be the only one that it does not give.
    fn gives_up_child(&self, service: &ServiceMirror, sender: &str) -> bool {
        self.child_retries >= MAXIMUM_CHILD_RETRIES && !service.omitted_item(sender)
    }

    // Go on until the end of the group or of the root.
    pub(super) fn accept_indexed_child(
        &mut self,
        service: &mut ServiceMirror,
        sender: &str,
        root: ObjectId,
        index: i32,
    ) -> bool {
        let mut path = Path::new();
        let outcome = service.advance_individual(&mut self.children, |message| {
            read_path(message, sender, &mut path)
        });
        if matches!(outcome, Ok(EndIndividual::InProgress)) {
            return false;
        }
        let answer = match outcome {
            Ok(EndIndividual::Response(answer)) => answer,
            Ok(EndIndividual::Unsuccessful) if self.gives_up_child(service, sender) => None,
            _ => {
                self.come_back_to(index);
                return true;
            }
        };
        self.step = Step::Next;
        if service.mirror().collection_revision(root) != self.children_revision {
            return true;
        }
        let count = child_count(service, root);
        let answer = answer.filter(|is_child| !is_child || names_object(path.as_str()));
        let waits = matches!(self.priority, DiscoveryPriority::Background);
        match judge(answer, (index, count), (self.child_retries, waits)) {
            ChildAnswer::Keep => self.enqueue(&path),
            ChildAnswer::Skip => (self.partial, self.has_gap) = (true, true),
            ChildAnswer::End => {
                self.is_group_read = true;
                return true;
            }
            ChildAnswer::Retry => {
                self.come_back_to(index);
                return true;
            }
        }
        self.child_retries = 0;
        let next = index.saturating_add(1);
        if count.is_some_and(|count| next >= count) {
            self.is_group_read = true;
        } else {
            self.request_indexed_child(service, sender, root, next);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // One child that cannot be read does not hide the ones that come after it.
    #[test]
    fn a_child_that_cannot_be_read_is_left_out_alone() {
        use ChildAnswer::{End, Keep, Retry, Skip};
        for (answer, index, count, retries, waits, expected) in [
            (Some(true), 64, Some(200), 2, true, Keep),
            (None, 64, Some(200), 0, true, Retry),
            (None, 64, Some(200), UNUSABLE_RETRIES, true, Skip),
            (None, 64, Some(200), 0, false, Skip),
            // the one that never answers
            (None, 64, Some(200), MAXIMUM_CHILD_RETRIES, true, Skip),
            (Some(false), 64, Some(200), UNUSABLE_RETRIES, true, Skip),
            (Some(false), 200, Some(200), 0, true, End),
            (Some(false), 64, None, 0, true, End),
        ] {
            let judged = judge(answer, (index, count), (retries, waits));
            assert_eq!(judged, expected, "{answer:?} {index} {retries}");
        }
    }
}
