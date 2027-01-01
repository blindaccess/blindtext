//! The focus batch that advances without blocking the thread that presents (f11.031).
//!
//! The batch requests in rounds what is missing of the focused object and its ancestors, and
//! applies each reply to the mirror as soon as it arrives. `advance_batch_focus` does not wait: it
//! sends what fits, collects what there is, and opens the next round when the previous one has
//! finished. The blocking `batch_focus` uses these same pieces and only adds the wait.
//!
//! The storage lives in [`BatchFocus`] and is reused: the tasks and their texts, the targets and
//! the requests fit in fixed arrays and buffers, and `restart_batch_focus` leaves a batch ready for
//! another focus without reserving memory.

mod character_attributes;
mod collection;
mod document_index;
pub use character_attributes::RequestAttributesCharacter;
pub use collection::RequestCollection;
pub use document_index::DocumentIndex;
mod navigation_target;
mod notification_text;
pub use notification_text::RequestNotification;
mod focus_search;
pub use focus_search::RequestFocusSearch;
mod rescued_focus;
pub use rescued_focus::RequestFocusRescued;
mod related_name;
pub use related_name::RequestNameRelated;
mod action_list;
pub use action_list::RequestActions;
mod link_uri;
pub use link_uri::RequestUri;
mod extents;
pub use accessible_mirror::Extents;
pub use extents::RequestExtents;
mod hyperlink;
mod individual_query;
mod object_attributes;
pub use hyperlink::RequestLink;
pub use object_attributes::RequestObjectAttributes;
mod audio_stream;
pub use audio_stream::RequestStream;
mod progress_value;
pub use progress_value::RequestProgress;
mod value_current;
pub use value_current::RequestValueCurrent;
mod logical_parent;
pub use logical_parent::RequestParentLogical;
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
pub use audit::{FragmentReview, RequestReview, StripReview};
pub use label_at::RequestLabelAt;
pub use object_child::RequestObjectChild;
pub use review_focus::RequestReviewFocus;
pub use selected_child::RequestSelectedChild;
pub use table_headers::RequestTableHeaders;
pub use table_navigation::RequestTableNavigation;
pub use table_row::RequestTableRow;
pub use window_review::{RequestPageSummary, RequestWindowReview};

mod text_request;
pub use text_request::RequestText;
mod selection_document;
mod visited_link;
pub use visited_link::RequestVisitedLink;
mod selection_text;
pub use selection_text::RequestSelectionText;
mod processing_round;
mod scheduling;

pub use processing_round::BatchFocus;

// What a text has in the place of an object inside it.
const OBJECT_REPLACEMENT: char = '\u{fffc}';
// An application busy with a large page or on a slow computer answers seconds later.
const PATIENT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
/// Requests per round at most: each object for each query in the plan.
pub(super) const REQUESTS_PER_ROUND: usize =
    super::OBJECTS_PER_ROUND * crate::batch::QUERIES_OF_PLAN;
/// Bytes of the name of an application and of the path of an object, the same as in the mirror.
pub(super) const CAPACITY_REFERENCE: usize = accessible_mirror::MAXIMUM_PATH;
