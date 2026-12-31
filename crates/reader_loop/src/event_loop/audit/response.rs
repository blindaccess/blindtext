//! What the reader does when the lines of a review are ready.

use application_layer::queries::StateReview;
use domain::ReviewSearch;
use messages::screen_reader::ReviewNotice;

use super::ReviewAction;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in super::super) enum AuditResponse {
    Activate(u32),
    Prime(u32),
    ReadOut(u32, ReviewAction),
    FollowFocus(u32),
    FollowFragment(u32),
    FocusReviewed(u32),
    /// The focus and the caret went to the review while the view changed.
    FocusMoved(u32),
    Search(u32, ReviewSearch),
}

impl AuditResponse {
    pub(super) fn cause(self) -> u32 {
        match self {
            Self::Activate(cause)
            | Self::Prime(cause)
            | Self::ReadOut(cause, _)
            | Self::FollowFocus(cause)
            | Self::FollowFragment(cause)
            | Self::FocusReviewed(cause)
            | Self::FocusMoved(cause)
            | Self::Search(cause, _) => cause,
        }
    }

    pub(super) fn notice(self, current_status: StateReview) -> Option<ReviewNotice> {
        match (self, current_status) {
            (Self::Activate(_), StateReview::CompleteState) => Some(ReviewNotice::Active),
            (Self::Activate(_), _) => Some(ReviewNotice::ActivePartial),
            (Self::ReadOut(..), StateReview::CompleteState)
            | (
                Self::Prime(_)
                | Self::FollowFocus(_)
                | Self::FollowFragment(_)
                | Self::FocusReviewed(_)
                | Self::FocusMoved(_)
                | Self::Search(..),
                _,
            ) => None,
            (Self::ReadOut(..), _) => Some(ReviewNotice::PartialView),
        }
    }

    // What to read when the lines are ready, if they were asked to be read.
    pub(super) const fn action(self) -> Option<ReviewAction> {
        match self {
            Self::Activate(_) => Some(ReviewAction::READ_LINE),
            Self::ReadOut(_, action) => Some(action),
            _ => None,
        }
    }

    // The automatic prewarm stays silent if the document offers no text.
    pub(super) fn missing_text(self) -> Option<u32> {
        (!matches!(self, Self::Prime(_) | Self::FollowFragment(_))).then(|| self.cause())
    }
}
