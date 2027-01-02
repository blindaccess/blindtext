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
pub(crate) type AppQueries = <Live as ApplicationLink>::Applications;
/// The events of one round.
pub(crate) type Batch = <Live as ApplicationLink>::Batch;

// The storage of each question.
pub(crate) type BatchFocus = <AppQueries as CardQueries>::CardQuestion;
pub(crate) type DocumentIndex = <AppQueries as PageIndexQueries>::Index;
pub(crate) type RequestActions = <AppQueries as ActionQueries>::Question;
pub(crate) type RequestAttributesCharacter = <AppQueries as FormatQueries>::Question;
pub(crate) type RequestCollection = <AppQueries as CollectionQueries>::Question;
pub(crate) type RequestExtents = <AppQueries as ExtentsQueries>::Question;
pub(crate) type RequestFocusRescued = <AppQueries as FocusConfirmationQueries>::Question;
pub(crate) type RequestFocusSearch = <AppQueries as FocusSearchQueries>::Question;
pub(crate) type RequestLabelAt = <AppQueries as LabelQueries>::Question;
pub(crate) type RequestLink = <AppQueries as LinkQueries>::Question;
pub(crate) type RequestNameRelated = <AppQueries as NameQueries>::Question;
pub(crate) type RequestNotification = <AppQueries as NoticeQueries>::Question;
pub(crate) type RequestObjectAttributes = <AppQueries as AttributeQueries>::Question;
pub(crate) type RequestObjectChild = <AppQueries as ChildQueries>::Question;
pub(crate) type RequestPageSummary = <AppQueries as PageSummaryQueries>::Question;
pub(crate) type RequestParentLogical = <AppQueries as ParentQueries>::Question;
pub(crate) type RequestProgress = <AppQueries as ProgressQueries>::Question;
pub(crate) type RequestReviewFocus = <AppQueries as ReviewFocusQueries>::Question;
pub(crate) type RequestRowLabels = <AppQueries as RowLabelQueries>::Question;
pub(crate) type RequestSelectedChild = <AppQueries as ChosenChildQueries>::Question;
pub(crate) type RequestSelectionText = <AppQueries as SelectionQueries>::Question;
pub(crate) type RequestStream = <AppQueries as FlowQueries>::Question;
pub(crate) type RequestTableHeaders = <AppQueries as HeaderQueries>::Question;
pub(crate) type RequestTableNavigation = <AppQueries as CellQueries>::Question;
pub(crate) type RequestTableRow = <AppQueries as TableRowQueries>::Question;
pub(crate) type RequestText = <AppQueries as TextQueries>::Question;
pub(crate) type RequestUri = <AppQueries as AddressQueries>::Question;
pub(crate) type RequestValueCurrent = <AppQueries as ValueQueries>::Question;
pub(crate) type RequestVisitedLink = <AppQueries as VisitedLinkQueries>::Question;
pub(crate) type RequestWindowReview = <AppQueries as ReviewQueries>::Question;
