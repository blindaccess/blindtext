use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};

use crate::applications::AppQueries;
use crate::applications::RequestUri;
use accessible_mirror::{
    Mirror,
    navigation_target::{find_document, web_document},
};
use application_layer::queries::{AddressQueries, AskedAddress, Reply};
use domain::{ObjectId, ReviewBookmark, ReviewCursor, ReviewPoint, ReviewRows, Role, TextFixed};

use super::super::desk::Desk;
use super::AuditOrigin;
use super::{AuditResponse, Review, ReviewFlat};

const MAXIMUM_DOCUMENT_POSITIONS: usize = 32;
const DOCUMENT_URI_BYTES: usize = 2048;

// Keep recent positions in the current accessibility session.
#[derive(Default)]
pub(in super::super) struct WebPositions(VecDeque<SavedWebPosition>);

// Identify a page within its browser window without retaining its address.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct WebPageKey {
    window: ObjectId,
    fingerprint: u64,
}

// Hold the provider point and a fallback for rebuilt accessibility trees.
#[derive(Clone, Copy)]
pub(super) struct SavedWebPosition {
    pub(super) document: ObjectId,
    pub(super) point: Option<ReviewPoint>,
    pub(super) page: Option<WebPageKey>,
    pub(super) bookmark: Option<ReviewBookmark>,
}

impl SavedWebPosition {
    // Prefer the provider point when its object survived navigation.
    pub(super) fn locate(self, cursor: &mut ReviewCursor, rows: &ReviewRows) -> bool {
        self.point
            .is_some_and(|point| cursor.locate_source(rows, point))
            || self
                .bookmark
                .is_some_and(|bookmark| cursor.locate_bookmark(rows, bookmark))
    }
}

// Resolve the optional address alongside the text request.
pub(super) struct WebReviewIdentity {
    window: ObjectId,
    request: RequestUri,
    pub(super) page: Option<WebPageKey>,
}

impl WebReviewIdentity {
    // Scope the optional address lookup to the browser window.
    pub(super) fn start(service: &mut AppQueries, document: ObjectId) -> Option<Box<Self>> {
        let window = find_document(service.mirror(), document, |view| {
            matches!(view.role, Role::Pane | Role::WindowOfApplication)
        })?;
        let mut identity = Box::new(Self {
            window,
            request: RequestUri::default(),
            page: None,
        });
        service
            .start_document_uri(&mut identity.request, document)
            .then_some(identity)
    }

    // Retain a fingerprint only for complete, unambiguous addresses.
    pub(super) fn advance(&mut self, service: &mut AppQueries) -> bool {
        if !self.request.active_state() {
            return false;
        }
        let mut address = TextFixed::<DOCUMENT_URI_BYTES>::new();
        match service.advance_uri(&mut self.request, &mut address) {
            Ok(Reply::Pending) => true,
            Ok(Reply::Ready(())) => {
                self.page = self.page_key(&address);
                false
            }
            _ => {
                self.cancel(service);
                false
            }
        }
    }

    // Release the outstanding address lookup.
    pub(super) fn cancel(&mut self, service: &mut AppQueries) {
        service.cancel_uri(&mut self.request);
    }

    // Blank and inline frames have no unique address.
    fn page_key(&self, address: &TextFixed<DOCUMENT_URI_BYTES>) -> Option<WebPageKey> {
        if address.trimmed() || address.is_empty() || address.as_str().starts_with("about:") {
            return None;
        }
        let mut fingerprint = DefaultHasher::new();
        address.as_str().hash(&mut fingerprint);
        Some(WebPageKey {
            window: self.window,
            fingerprint: fingerprint.finish(),
        })
    }
}

impl ReviewFlat {
    // The page, if it is what is being read. A field of it has a place of its own.
    fn reviewed_page(&self) -> Option<ObjectId> {
        self.web_document
            .filter(|_| self.origin_state == AuditOrigin::WebDocument)
    }
}

impl WebPositions {
    // Replace the saved point for a page and evict the oldest position.
    pub(super) fn remember(&mut self, position: SavedWebPosition) {
        self.0
            .retain(|previous| !position_matches(*previous, position.document, position.page));
        if self.0.len() == MAXIMUM_DOCUMENT_POSITIONS {
            self.0.pop_front();
        }
        self.0.push_back(position);
    }

    // Restore a position only for requests that open a review.
    fn restore(
        &self,
        document: Option<ObjectId>,
        page: Option<WebPageKey>,
        response: AuditResponse,
    ) -> Option<SavedWebPosition> {
        let document = document?;
        if !matches!(
            response,
            AuditResponse::Activate(_) | AuditResponse::Prime(_)
        ) {
            return None;
        }
        self.0
            .iter()
            .rev()
            .copied()
            .find(|&position| position_matches(position, document, page))
    }

    // Check the original point against the current document before using it.
    pub(super) fn restore_for(
        &self,
        audit: &ReviewFlat,
        response: AuditResponse,
        mirror: &Mirror,
    ) -> Option<SavedWebPosition> {
        let page = audit
            .web_identity
            .as_ref()
            .and_then(|identity| identity.page);
        self.restore(audit.reviewed_page(), page, response)
            .map(|mut saved| {
                saved.point = saved
                    .point
                    .filter(|point| web_document(mirror, point.object) == audit.web_document);
                saved
            })
    }

    // Avoid holding the first review for a lookup with nothing to restore.
    pub(super) fn has_saved_pages(&self) -> bool {
        self.0.iter().any(|position| position.page.is_some())
    }
}

// Prefer page identity when both providers supplied an address.
fn position_matches(
    position: SavedWebPosition,
    document: ObjectId,
    page: Option<WebPageKey>,
) -> bool {
    position
        .page
        .zip(page)
        .map_or(position.document == document, |(previous, current)| {
            previous == current
        })
}

impl Review {
    // Save the provider point and the fallback before discarding the review.
    pub(super) fn save_web_position(&mut self, desk: &mut Desk, audit: &ReviewFlat) {
        let Some(document) = audit.reviewed_page() else {
            return;
        };
        let mirror = desk.live.service_ref().mirror();
        let point = audit
            .cursor
            .source_position(&audit.rows)
            .filter(|point| web_document(mirror, point.object) == Some(document));
        let page = audit
            .web_identity
            .as_ref()
            .and_then(|identity| identity.page);
        let bookmark = page.and_then(|_| audit.cursor.bookmark(&audit.rows));
        if point.is_some() || bookmark.is_some() {
            self.positions.remember(SavedWebPosition {
                document,
                point,
                page,
                bookmark,
            });
        }
    }
}
