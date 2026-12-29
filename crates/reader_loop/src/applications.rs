//! Which applications the loop talks with. It is the only place that names who brings them: everywhere else
//! the loop asks through the ports of `application_layer::queries`.

use application_layer::queries::{
    ActionQueries, AddressQueries, ApplicationLink, AttributeQueries, CardQueries, CellQueries,
    ChildQueries, ChosenChildQueries, CollectionQueries, ExtentsQueries, FlowQueries,
    FocusConfirmationQueries, FocusSearchQueries, FormatQueries, HeaderQueries, LabelQueries,
    LinkQueries, NameQueries, NoticeQueries, PageIndexQueries, PageSummaryQueries, ParentQueries,
    ProgressQueries, ReviewFocusQueries, ReviewQueries, RowLabelQueries, SelectionQueries,
    TableRowQueries, TextQueries, ValueQueries, VisitedLinkQueries,
};
use infrastructure_atspi::access_path::BusEnvironment;
use infrastructure_atspi::service_reconnectable::ServiceReconnectable;

/// The connection with the applications, which mends itself.
pub type Live = ServiceReconnectable<fn() -> BusEnvironment>;
/// The applications, to ask them something.
pub(crate) type Service = <Live as ApplicationLink>::Applications;
/// The events of one round.
pub(crate) type Batch = <Live as ApplicationLink>::Batch;

// The storage of each question.
pub(crate) type BatchFocus = <Service as CardQueries>::CardQuestion;
pub(crate) type DocumentIndex = <Service as PageIndexQueries>::Index;
pub(crate) type RequestActions = <Service as ActionQueries>::Question;
pub(crate) type RequestAttributesCharacter = <Service as FormatQueries>::Question;
pub(crate) type RequestCollection = <Service as CollectionQueries>::Question;
pub(crate) type RequestExtents = <Service as ExtentsQueries>::Question;
pub(crate) type RequestFocusRescued = <Service as FocusConfirmationQueries>::Question;
pub(crate) type RequestFocusSearch = <Service as FocusSearchQueries>::Question;
pub(crate) type RequestLabelAt = <Service as LabelQueries>::Question;
pub(crate) type RequestLink = <Service as LinkQueries>::Question;
pub(crate) type RequestNameRelated = <Service as NameQueries>::Question;
pub(crate) type RequestNotification = <Service as NoticeQueries>::Question;
pub(crate) type RequestObjectAttributes = <Service as AttributeQueries>::Question;
pub(crate) type RequestObjectChild = <Service as ChildQueries>::Question;
pub(crate) type RequestPageSummary = <Service as PageSummaryQueries>::Question;
pub(crate) type RequestParentLogical = <Service as ParentQueries>::Question;
pub(crate) type RequestProgress = <Service as ProgressQueries>::Question;
pub(crate) type RequestReviewFocus = <Service as ReviewFocusQueries>::Question;
pub(crate) type RequestRowLabels = <Service as RowLabelQueries>::Question;
pub(crate) type RequestSelectedChild = <Service as ChosenChildQueries>::Question;
pub(crate) type RequestSelectionText = <Service as SelectionQueries>::Question;
pub(crate) type RequestStream = <Service as FlowQueries>::Question;
pub(crate) type RequestTableHeaders = <Service as HeaderQueries>::Question;
pub(crate) type RequestTableNavigation = <Service as CellQueries>::Question;
pub(crate) type RequestTableRow = <Service as TableRowQueries>::Question;
pub(crate) type RequestText = <Service as TextQueries>::Question;
pub(crate) type RequestUri = <Service as AddressQueries>::Question;
pub(crate) type RequestValueCurrent = <Service as ValueQueries>::Question;
pub(crate) type RequestVisitedLink = <Service as VisitedLinkQueries>::Question;
pub(crate) type RequestWindowReview = <Service as ReviewQueries>::Question;
