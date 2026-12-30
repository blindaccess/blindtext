//! Extend the review after its first lines are available.

use std::ops::Range;

use crate::applications::RequestWindowReview;
use crate::applications::Service;
use accessible_mirror::Mirror;
use application_layer::queries::{AskedReview, ReviewQueries, StateReview};
use domain::{AccessibleEvent, NavigationDirection, ObjectId, ReviewCursor, ReviewRows, Role};

use super::{AuditOrigin, ReaderLoop, ReviewFlat};

const ENCLOSING_LEVELS: usize = 4;
const LINES_AHEAD: usize = 24;

#[derive(Default)]
pub(super) enum ReviewExpansion {
    #[default]
    Idle,
    Queued,
    /// Waiting to start again, with the times that the page has changed so far.
    Restarted(u8),
    Reading {
        revision: u64,
        request: Box<RequestWindowReview>,
        restarts: u8,
    },
}

/// Times that a page can change its objects before its lines are taken as they are.
const MAXIMUM_RESTARTS: u8 = 4;

impl ReviewExpansion {
    // Queue expansion only when the first request was restricted to nearby text.
    pub(super) fn for_request(request: &RequestWindowReview) -> Self {
        if request.nearby_only() {
            Self::Queued
        } else {
            Self::Idle
        }
    }

    // Mark changes that affect the uncommitted text.
    pub(super) fn note_event(&mut self, mirror: &Mirror, event: &AccessibleEvent<'_>) {
        // The request reads again by itself a source whose text has changed.
        if let Self::Reading { request, .. } = self {
            request.note_event(mirror, event);
        }
    }

    // Release pending provider requests when review is closed.
    pub(super) fn cancel(&mut self, service: &mut Service) {
        if let Self::Reading { mut request, .. } = std::mem::take(self) {
            service.cancel_window_review(&mut request);
        }
    }

    // Start again when the page has other objects, unless it never stops changing them.
    fn restart_if_changed(&mut self, service: &mut Service, revision: u64) -> bool {
        let Self::Reading {
            revision: started,
            request,
            restarts,
        } = self
        else {
            return false;
        };
        let changed = *started != revision || request.targets_changed();
        if !changed || *restarts >= MAXIMUM_RESTARTS {
            return false;
        }
        let restarts = *restarts + 1;
        self.cancel(service);
        *self = Self::Restarted(restarts);
        true
    }

    // Progress the expanded document while its tree revision is current.
    fn advance(
        &mut self,
        service: &mut Service,
        document: ObjectId,
        nearby: &RequestWindowReview,
        children: Option<Range<u32>>,
    ) -> Option<RequestWindowReview> {
        let revision = service.mirror().collection_revision(document)?;
        if self.restart_if_changed(service, revision) {
            return None;
        }
        match self {
            Self::Idle => return None,
            Self::Queued | Self::Restarted(_) => {
                let restarts = match self {
                    Self::Restarted(restarts) => *restarts,
                    _ => 0,
                };
                let request = service.request_expanded_document_review(nearby, children)?;
                *self = Self::Reading {
                    revision,
                    request: Box::new(request),
                    restarts,
                };
            }
            Self::Reading { request, .. } => {
                if service.advance_expanded_review(request) != StateReview::InProgress
                    && let Self::Reading { request, .. } = std::mem::take(self)
                {
                    return Some(*request);
                }
            }
        }
        None
    }
}

impl ReviewFlat {
    // Read the rest of a page whose first lines arrived incomplete.
    pub(super) fn expand_partial(&mut self, status: StateReview) {
        if status != StateReview::CompleteState {
            self.queue_expansion();
        }
    }

    // Only a page has more lines than the ones of its window, and any other wait would never end.
    fn queue_expansion(&mut self) {
        if self.origin_state == AuditOrigin::WebDocument
            && matches!(self.expansion, ReviewExpansion::Idle)
        {
            self.expansion = ReviewExpansion::Queued;
        }
    }

    // Leave the places that were still being looked for, because the user has chosen another one.
    pub(super) const fn forget_destinations(&mut self) {
        self.unplaced = None;
        self.misplaced = false;
        self.returning = None;
    }

    // Move to a jump target or remember it until its lines are read.
    pub(super) fn place_cursor(&mut self, mirror: &Mirror, object: ObjectId) {
        self.forget_destinations();
        let placed = locate_or_enclosing(&mut self.cursor, &self.rows, mirror, object);
        self.unplaced = (!placed).then_some(object);
        if !placed {
            self.queue_expansion();
        }
    }

    // Read around an object that has no lines yet, and go there when they come.
    pub(super) fn wait_for(&mut self, object: ObjectId) {
        self.unplaced = Some(object);
        self.misplaced = false;
        self.queue_expansion();
    }

    // Tell whether lines are on their way, so that an edge is not taken as the end.
    pub(super) const fn expanding(&self) -> bool {
        !matches!(self.expansion, ReviewExpansion::Idle)
    }

    // Name the object to read around: the jump target or the one under the cursor.
    fn reading_object(&self) -> ObjectId {
        self.unplaced
            .or_else(|| Some(self.cursor.source_position(&self.rows)?.object))
            .unwrap_or(self.request.anchor())
    }

    // Avoid reading from the old position while the target is still missing.
    pub(super) fn awaits_target(&self) -> bool {
        self.unplaced.is_some() && self.expanding()
    }

    // Keep the published review until the new rows can restore its cursor.
    fn publish_expansion(&mut self, service: &mut Service, request: RequestWindowReview) {
        let rows = ReviewRows::from_document_fragments(request.document_fragments());
        let wanted = self.unplaced.take();
        let target = wanted.and_then(|object| {
            let mut cursor = ReviewCursor::default();
            locate_or_enclosing(&mut cursor, &rows, service.mirror(), object).then_some(cursor)
        });
        let saved = self.returning.and_then(|saved| {
            let mut cursor = ReviewCursor::default();
            saved.locate(&mut cursor, &rows).then_some(cursor)
        });
        if saved.is_some() {
            self.returning = None;
        }
        self.misplaced = wanted.is_some() && saved.is_none() && target.is_none();
        let Some(cursor) = saved
            .or(target)
            .or_else(|| expansion_cursor(&self.cursor, &self.rows, &rows))
        else {
            return;
        };
        service.cancel_window_review(&mut self.request);
        self.stale_item = request.has_late_changes();
        self.request = request;
        self.rows = rows;
        self.cursor = cursor;
    }
}

// Find the object or the paragraph that carries its text.
fn locate_or_enclosing(
    cursor: &mut ReviewCursor,
    rows: &ReviewRows,
    mirror: &Mirror,
    object: ObjectId,
) -> bool {
    std::iter::successors(Some(object), |&id| {
        mirror
            .accessible_object(id)
            .filter(|view| view.role != Role::DocumentWeb)
            .and_then(|view| view.parent_node)
    })
    .take(ENCLOSING_LEVELS)
    .any(|id| cursor.locate_object(rows, id))
}

// Restore the provider position or keep the old review when it is missing.
fn expansion_cursor(
    previous: &ReviewCursor,
    previous_rows: &ReviewRows,
    rows: &ReviewRows,
) -> Option<ReviewCursor> {
    rows.get(0)?;
    let mut cursor = ReviewCursor::default();
    let restored = if let Some(point) = previous.source_position(previous_rows) {
        cursor.locate_source(rows, point)
    } else {
        previous
            .bookmark(previous_rows)
            .is_none_or(|bookmark| cursor.locate_bookmark(rows, bookmark))
    };
    restored.then_some(cursor)
}

impl ReaderLoop {
    // Publish farther lines silently and retain the current review position.
    pub(in super::super) fn advance_review_expansion(&mut self) {
        if self.details.pending.is_some() {
            return;
        }
        let Some(document) = self
            .commands
            .audit
            .as_ref()
            .filter(|audit| audit.origin_state == AuditOrigin::WebDocument)
            .and_then(|audit| audit.web_document)
        else {
            return;
        };
        if !self.document_discovered(document) {
            return;
        }
        let Some(audit) = self.commands.audit.as_ref() else {
            return;
        };
        // A jump replaces every row, so changes in the old ones must not hold it back.
        let outdated = audit.stale_item && !audit.awaits_target();
        if audit.response.is_some() || audit.focus_exchange.is_some() || outdated {
            return;
        }
        let (object, idle) = (audit.reading_object(), !audit.expanding());
        if self.request_missing_group(document, object) || idle {
            return;
        }
        let children = self.readable_children(object);
        let Some(audit) = self.commands.audit.as_mut() else {
            return;
        };
        let service = self.live.service();
        if let Some(request) = audit
            .expansion
            .advance(service, document, &audit.request, children)
        {
            audit.publish_expansion(service, request);
        }
    }

    // Keep the current rows readable until the next group is ready.
    fn request_missing_group(&mut self, document: ObjectId, object: ObjectId) -> bool {
        let Some(audit) = self.commands.audit.as_ref() else {
            return false;
        };
        let idle = !audit.expanding();
        let sides = [
            (audit.unplaced.is_some(), None),
            (
                idle && audit.cursor.near_end(&audit.rows, LINES_AHEAD),
                Some(NavigationDirection::Next),
            ),
            (
                idle && audit.cursor.near_start(&audit.rows, LINES_AHEAD),
                Some(NavigationDirection::Previous),
            ),
        ];
        let requested = sides
            .into_iter()
            .any(|(needed, side)| needed && self.extend_review_document(document, object, side));
        if requested && let Some(audit) = self.commands.audit.as_mut() {
            audit.expansion.cancel(self.live.service());
            audit.expansion = ReviewExpansion::Queued;
        }
        requested
    }
}

#[cfg(test)]
mod tests {
    use domain::{NavigationDirection, ReviewFragment, ReviewPoint, ReviewUnit};

    use super::*;

    // Give each line an independent provider identity.
    fn rows(sources: &[(u32, &str)]) -> ReviewRows {
        ReviewRows::from_document_fragments(sources.iter().map(|&(id, text)| ReviewFragment {
            text,
            window_position: None,
            source: ReviewPoint {
                object: ObjectId::new(id).unwrap(),
                offset: 0,
            },
            continues_line: false,
            measure: domain::RunMeasure::default(),
        }))
    }

    // Restore the offset even when an earlier group adds lines before it.
    #[test]
    fn expansion_preserves_provider_position() {
        let previous_rows = rows(&[(2, "Station"), (3, "Departure")]);
        let mut previous = ReviewCursor::default();
        assert!(previous.step(
            &previous_rows,
            ReviewUnit::Character,
            NavigationDirection::Next
        ));
        let expanded = rows(&[(1, "Timetable"), (2, "Station"), (3, "Departure")]);
        let cursor = expansion_cursor(&previous, &previous_rows, &expanded).unwrap();
        assert_eq!(
            cursor.source_position(&expanded),
            previous.source_position(&previous_rows)
        );
        assert_eq!(cursor.read(&expanded, ReviewUnit::Line), Some("Station"));
    }

    // A timed-out request may return rows without the station being read.
    #[test]
    fn expansion_without_provider_position_preserves_old_rows() {
        let previous_rows = rows(&[(2, "Station")]);
        let previous = ReviewCursor::default();
        let partial = rows(&[(1, "Timetable")]);
        assert!(expansion_cursor(&previous, &previous_rows, &partial).is_none());
        assert_eq!(
            previous.read(&previous_rows, ReviewUnit::Line),
            Some("Station")
        );
    }
}
