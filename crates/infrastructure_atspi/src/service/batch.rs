//! The focus batch that advances without blocking the thread that presents (f11.031).
//!
//! The batch requests in rounds what is missing of the focused object and its ancestors, and
//! applies each reply to the mirror as soon as it arrives. `avanzar_lote_foco` does not wait: it
//! sends what fits, collects what there is, and opens the next round when the previous one has
//! finished. The blocking `lote_foco` uses these same pieces and only adds the wait.
//!
//! The storage lives in [`BatchFocus`] and is reused: the tasks and their texts, the targets and
//! the requests fit in fixed arrays and buffers, and `reiniciar_lote_foco` leaves a batch ready for
//! another focus without reserving memory.

mod character_attributes;
mod collection;
mod document_index;
pub use character_attributes::{
    RequestAttributesCharacter, SegmentFormat, StateAttributesCharacter,
};
pub use collection::{
    CollectionOrigin, CollectionReply, RESULT_LIMIT, RequestCollection, mirror_collection,
};
pub(crate) use document_index::is_indexed;
pub use document_index::{DocumentIndex, IndexedJump, compare_places, structural_roles};
mod navigation_target;
mod notification_text;
pub use notification_text::{AccessibleNotice, NotificationStartError, RequestNotification};
mod focus_search;
pub use focus_search::{FocusSearchReply, RequestFocusSearch};
mod rescued_focus;
pub use rescued_focus::{RequestFocusRescued, StateFocusRescued};
mod related_name;
pub use related_name::{RelatedNameState, RequestNameRelated};
mod action_list;
pub use action_list::{AvailableAction, ObjectActions, RequestActions};
mod link_uri;
pub use link_uri::RequestUri;
mod extents;
pub use crate::mirror::Extents;
pub use extents::{RequestExtents, StateExtents};
mod hyperlink;
mod individual_query;
mod object_attributes;
pub use crate::batch::IndexLink;
pub use hyperlink::{RequestLink, StateLink};
pub use object_attributes::{ObjectAttributesReply, RequestObjectAttributes};
mod audio_stream;
pub use audio_stream::{RequestStream, StateStream};
mod progress_value;
pub use progress_value::{ProgressResponse, RequestProgress};
mod value_current;
pub use value_current::{RequestValueCurrent, StateValueCurrent};
mod logical_parent;
pub use logical_parent::{RequestParentLogical, StateParentLogical};
mod audit;
mod object_child;
mod requests;
mod review_focus;
mod row_labels;
pub use row_labels::RequestRowLabels;
mod label_at;
mod selected_child;
mod table_headers;
mod table_navigation;
mod table_row;
mod window_review;
pub use audit::{FragmentReview, RequestReview, StateReview, StripReview};
pub use label_at::RequestLabelAt;
pub use object_child::{ObjectChildReply, RequestObjectChild};
pub use review_focus::{RequestReviewFocus, ReviewFocusCall, ReviewFocusReply};
pub use selected_child::{RequestSelectedChild, SelectedChildReply};
pub use table_headers::{HeaderSources, RequestTableHeaders};
pub use table_navigation::{RequestTableNavigation, TableNavigationQuery, TableNavigationReply};
pub use table_row::RequestTableRow;
pub use window_review::{RequestPageSummary, RequestWindowReview};

mod spoken_text;
pub use spoken_text::{RequestText, StateText, TextGranularity};
mod selection_document;
pub use selection_document::SelectionDocument;
mod visited_link;
pub use visited_link::RequestVisitedLink;
mod selection_text;
pub use selection_text::{
    QuerySelectionText, RequestSelectionText, SelectionDifference, SelectionStartError,
    StateSelectionText,
};
mod processing_round;
mod scheduling;

pub use processing_round::{BatchFocus, StateBatchFocus};

// What a text has in the place of an object inside it.
const OBJECT_REPLACEMENT: char = '\u{fffc}';
// An application busy with a large page or on a slow computer answers seconds later.
const PATIENT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
/// Requests per round at most: each object for each query in the plan.
pub(super) const REQUESTS_PER_ROUND: usize =
    super::OBJECTS_PER_ROUND * crate::batch::QUERIES_OF_PLAN;
/// Bytes of the name of an application and of the path of an object, the same as in the mirror.
pub(super) const CAPACITY_REFERENCE: usize = crate::mirror::MAXIMUM_PATH;
