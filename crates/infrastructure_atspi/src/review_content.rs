//! Share completed review ranges while a new set of sources is prepared.

use std::collections::HashMap;
use std::sync::Arc;

use domain::{ObjectId, RangeText, State, TextFixed};

use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_COMPONENT, INTERFACE_ORG_A11Y_ATSPI_TEXT,
};
use crate::mirror::{ViewObject, table::option_flags};

pub(crate) const BYTES_FRAGMENT: usize = 1024;

// Screen-order review needs a visible text provider with geometry.
pub(crate) fn reviewable_text(view: &ViewObject<'_>) -> bool {
    reviewable_in_state(view, State::VisibleInScreen)
        && view.interfaces.has(INTERFACE_ORG_A11Y_ATSPI_COMPONENT)
}

// Document order can include text providers without geometry.
pub(crate) fn reviewable_document_text(view: &ViewObject<'_>, expanded: bool) -> bool {
    reviewable_in_state(view, State::VisibleInScreen)
        || (expanded && reviewable_in_state(view, State::Visible))
}

// Admit only current, public text in the requested visibility state.
fn reviewable_in_state(view: &ViewObject<'_>, visible: State) -> bool {
    const REQUIRED: u16 = option_flags::OBSOLETE_ROLE
        | option_flags::OBSOLETE_STATES
        | option_flags::OBSOLETE_INTERFACES;
    !view.defunct()
        && !view.obsolete(REQUIRED)
        && !view.role.is_private()
        && view.states.includes(visible)
        && view.interfaces.has(INTERFACE_ORG_A11Y_ATSPI_TEXT)
}

// Store the vertical bounds reported for a line of text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StripReview {
    pub y: i32,
    pub high: i32,
}

// Preserve the provider's text offsets and optional geometry.
#[derive(Debug, PartialEq, Eq)]
pub struct FragmentReview {
    pub range_extent: RangeText,
    pub spoken_text: TextFixed<BYTES_FRAGMENT>,
    pub strip_off: Option<StripReview>,
    /// The application counts some characters of the whole text as two places.
    pub is_wide: bool,
}

// Represent progress and completeness independently of the provider transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateReview {
    InProgress,
    CompleteState,
    Partial,
    FailedAttempt,
}

// Keep each object's text available until its next invalidation.
pub(crate) struct WindowReviewSource {
    pub id: ObjectId,
    pub content: Option<Arc<WindowReviewContent>>,
}

// Share immutable completed fragments between overlapping reviews.
pub(crate) struct WindowReviewContent {
    pub fragments: Vec<FragmentReview>,
    pub x: Option<i32>,
    pub status: StateReview,
}

// Copy only complete sources by identity and return the first unread position.
pub(crate) fn reuse_completed_sources(
    previous: &[WindowReviewSource],
    sources: &mut [WindowReviewSource],
) -> usize {
    let reusable: HashMap<_, _> = previous
        .iter()
        .filter_map(|source| {
            let content = source.content.as_ref()?;
            (content.status == StateReview::CompleteState).then_some((source.id, content))
        })
        .collect();
    for source in sources.iter_mut() {
        if let Some(content) = reusable.get(&source.id) {
            source.content = Some(Arc::clone(content));
        }
    }
    sources
        .iter()
        .position(|source| source.content.is_none())
        .unwrap_or(sources.len())
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::mirror::{LimitsMirror, Mirror, interfaces::Interfaces};
    use domain::{Role, StateSet};
    use std::fmt::Write as _;

    // A text-only object can be read in document order without a screen rectangle.
    #[test]
    fn document_review_accepts_text_without_component() {
        let mut mirror = Mirror::new_item(LimitsMirror {
            applications: 1,
            objects_per_application: 4,
            bytes_arena: 1024,
        })
        .unwrap();
        mirror.register_application(":1.1").unwrap();
        let mut text = mirror.edit(":1.1", "/text").unwrap();
        let mut interfaces = Interfaces::default();
        interfaces.add_to_end(INTERFACE_ORG_A11Y_ATSPI_TEXT);
        text.interfaces(interfaces);
        text.role(Role::Paragraph.input_value());
        let mut states = StateSet::default();
        states.insert_item(State::Visible);
        states.insert_item(State::VisibleInScreen);
        text.states(states);
        text.index_card("Station", "", 0, Some((":1.1", "/org/a11y/atspi/null")));

        let id = text.id().unwrap();
        let view = mirror.accessible_object(id).unwrap();
        assert!(reviewable_document_text(&view, false));
        assert!(!reviewable_text(&view));

        // The expanded extent may read offscreen text and still excludes passwords.
        states.remove_from(State::VisibleInScreen);
        mirror.edit(":1.1", "/text").unwrap().states(states);
        let view = mirror.accessible_object(id).unwrap();
        assert!(!reviewable_document_text(&view, false));
        assert!(reviewable_document_text(&view, true));
        mirror
            .edit(":1.1", "/text")
            .unwrap()
            .role(Role::FieldOfPassword.input_value());
        assert!(!reviewable_document_text(
            &mirror.accessible_object(id).unwrap(),
            true
        ));
    }

    // Build a source with a known provider completion status.
    fn source(id: u32, status: Option<StateReview>) -> WindowReviewSource {
        let mut spoken_text = TextFixed::new_item();
        spoken_text.write_str("Station").unwrap();
        WindowReviewSource {
            id: ObjectId::new_item(id).unwrap(),
            content: status.map(|status| {
                Arc::new(WindowReviewContent {
                    fragments: vec![FragmentReview {
                        range_extent: RangeText::new_item(0, 7, 7).unwrap(),
                        spoken_text,
                        strip_off: Some(StripReview { y: 12, high: 10 }),
                        is_wide: false,
                    }],
                    x: Some(4),
                    status,
                })
            }),
        }
    }

    // Retain complete ranges, retry partial and failed queries, and read new objects.
    #[test]
    fn expansion_reuses_only_complete_ranges() {
        let previous = [
            source(2, Some(StateReview::CompleteState)),
            source(3, Some(StateReview::Partial)),
            source(4, None),
            source(5, Some(StateReview::FailedAttempt)),
            source(6, Some(StateReview::InProgress)),
        ];
        let mut next = [
            source(2, None),
            source(3, None),
            source(4, None),
            source(5, None),
            source(6, None),
            source(7, None),
        ];
        assert_eq!(reuse_completed_sources(&previous, &mut next), 1);
        let previous_content = previous[0].content.as_ref().unwrap();
        let reused_content = next[0].content.as_ref().unwrap();
        assert!(Arc::ptr_eq(previous_content, reused_content));
        assert_eq!(reused_content.fragments[0].spoken_text.as_str(), "Station");
        assert_eq!(reused_content.fragments[0].range_extent.end_point(), 7);
        assert_eq!(
            reused_content.fragments[0].strip_off,
            Some(StripReview { y: 12, high: 10 })
        );
        assert_eq!(reused_content.x, Some(4));
        assert!(next[1..].iter().all(|source| source.content.is_none()));
    }

    // Skip the entire prefix when every retained object is already complete.
    #[test]
    fn complete_reused_sources_need_no_text_query() {
        let previous = [
            source(2, Some(StateReview::CompleteState)),
            source(3, Some(StateReview::CompleteState)),
        ];
        let mut next = [source(3, None), source(2, None)];
        assert_eq!(reuse_completed_sources(&previous, &mut next), next.len());
    }
}
