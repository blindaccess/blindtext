//! The object that a review belongs to.

use accessible_mirror::{
    Mirror,
    navigation_target::{Privacy, privacy_of, web_document},
};
use domain::ObjectId;

use super::super::BatchFocus;
use super::super::audit::ReviewScope;
use super::RequestWindowReview;
use super::targets::{refresh_review_targets, review_root};
use crate::access_path::AccessibleObject;
use crate::service::ServiceMirror;
use application_layer::queries::{AskedReview, CardQueries, StateBatchFocus};

/// Whether the objects around the focus were asked what they are, because one has another role.
pub(super) enum AnchorCheck {
    Pending,
    Asking(Box<BatchFocus>),
    Done,
}

impl AnchorCheck {
    // Look again at the objects around the focus, unless they are being asked.
    pub(super) fn start_again(&mut self) {
        if matches!(self, Self::Done) {
            *self = Self::Pending;
        }
    }
}

impl RequestWindowReview {
    /// Whether the page gained or lost text objects, and not only changed the text of one.
    #[must_use]
    pub(in crate::service) const fn targets_changed(&self) -> bool {
        self.targets_changed
    }

    // Name the origin, or the document once the focused object left the page.
    pub(super) fn live_origin(&self, mirror: &Mirror) -> (ObjectId, AccessibleObject) {
        let left = self.scope == ReviewScope::Document
            && web_document(mirror, self.anchor) != Some(self.root);
        mirror.reference(self.root).filter(|_| left).map_or_else(
            || (self.anchor, self.origin.clone()),
            |(sender, file_path)| {
                let document = AccessibleObject {
                    sender: sender.to_owned(),
                    file_path: file_path.to_owned(),
                };
                (self.root, document)
            },
        )
    }
}

impl ServiceMirror {
    // Ask for the roles around the focus that are not known any more, to know if it can be read.
    pub(super) fn confirm_anchor(&mut self, request: &mut RequestWindowReview) -> bool {
        if matches!(request.anchor_check, AnchorCheck::Pending) {
            request.anchor_check = self.ask_around(request);
        }
        let AnchorCheck::Asking(batch) = &mut request.anchor_check else {
            return true;
        };
        if matches!(
            self.advance_batch_focus(batch),
            Ok(StateBatchFocus::InProgress)
        ) {
            return false;
        }
        request.anchor_check = AnchorCheck::Done;
        let root = review_root(&self.mirror, request.anchor, request.scope);
        request.root = root.unwrap_or(request.root);
        request.targets_changed = true;
        refresh_review_targets(&self.mirror, request);
        request.next_source = 0;
        true
    }

    fn ask_around(&mut self, request: &RequestWindowReview) -> AnchorCheck {
        let is_in_doubt = request.scope == ReviewScope::Window
            && privacy_of(&self.mirror, request.anchor) == Privacy::InDoubt;
        if !is_in_doubt {
            return AnchorCheck::Done;
        }
        let origin = request.origin();
        self.start_batch_focus(origin.sender, origin.file_path)
            .map_or(AnchorCheck::Done, |batch| {
                AnchorCheck::Asking(Box::new(batch))
            })
    }

    // Leave the question about the roles when nobody waits for the review.
    pub(super) fn cancel_anchor_check(&mut self, request: &mut RequestWindowReview) {
        let check = std::mem::replace(&mut request.anchor_check, AnchorCheck::Done);
        if let AnchorCheck::Asking(mut batch) = check {
            self.cancel_batch_focus(&mut batch);
        }
    }
}
