//! Presentation rules for changes in live regions.

use crate::ClassAnnouncement;

/// Politeness declared by a live region.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LivePoliteness {
    Polite,
    Assertive,
}

impl LivePoliteness {
    /// Applies the same priority as the application's announcements.
    #[must_use]
    pub const fn announcement(self) -> ClassAnnouncement {
        match self {
            Self::Polite => ClassAnnouncement::AnnouncementPolite,
            Self::Assertive => ClassAnnouncement::AnnouncementAssertive,
        }
    }
}

/// Content change of a live region.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiveChange {
    Addition,
    Removal,
    Text,
}

/// Changes of interest declared by a region.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiveRelevance {
    pub additions: bool,
    pub removals: bool,
    pub text: bool,
}

impl Default for LiveRelevance {
    // ARIA announces additions and text changes by default.
    fn default() -> Self {
        Self {
            additions: true,
            removals: false,
            text: true,
        }
    }
}

impl LiveRelevance {
    /// Decides whether the type of change received is announced.
    #[must_use]
    pub const fn includes(self, change: LiveChange) -> bool {
        match change {
            LiveChange::Addition => self.additions,
            LiveChange::Removal => self.removals,
            LiveChange::Text => self.text,
        }
    }
}

/// Effective policy of a region within the document.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiveRegion {
    pub politeness: LivePoliteness,
    pub relevance: LiveRelevance,
    pub atomic: bool,
}
