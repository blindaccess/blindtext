//! What the reader asks of the applications, and what they answer.
//!
//! A question goes out without waiting. Its storage is looked at in each round until the answer is there.

mod actions;
mod application_ports;
mod connection;
mod focus;
mod focus_ports;
mod labels;
mod link_ports;
mod links;
mod name_ports;
mod notices;
mod object_ports;
mod replies;
mod review;
mod review_ports;
mod selection;
mod table_ports;
mod tables;
mod text;
mod text_ports;

pub use actions::{AvailableAction, ObjectActions};
pub use application_ports::{ApplicationLink, Applications, EVENTS_PER_BATCH, EventBatch};
pub use connection::NoticeBus;
pub use focus::{ResultBatch, StateBatchFocus, StateFocusRescued};
pub use focus_ports::{
    CardQueries, FocusConfirmationQueries, FocusSearchQueries, ReviewFocusQueries,
};
pub use labels::{LabelApplication, SourceLabel, Toolkit};
pub use link_ports::{
    ActionQueries, AddressQueries, AskedActions, AskedAddress, AskedLink, LinkQueries,
    VisitedLinkQueries,
};
pub use links::IndexLink;
pub use name_ports::{
    AskedName, AskedNotice, AskedRowLabels, LabelQueries, NameQueries, NoticeQueries,
    RowLabelQueries,
};
pub use notices::AccessibleNotice;
pub use object_ports::{
    AttributeQueries, ChildQueries, ChosenChildQueries, ExtentsQueries, ParentQueries,
    ProgressQueries, ValueQueries,
};
pub use replies::{QueryRefusal, Reply, Search};
pub use review::{IndexedJump, ReviewFocusCall, ReviewFocusReply, StateReview};
pub use review_ports::{
    AskedReview, CollectionQueries, PageIndex, PageIndexQueries, PageSummaryQueries, ReviewQueries,
};
pub use selection::{
    QuerySelectionText, SelectionDifference, SelectionDocument, StateSelectionText,
};
pub use table_ports::{AskedHeaders, AskedTableRow, CellQueries, HeaderQueries, TableRowQueries};
pub use tables::{HeaderSources, TableNavigationQuery, TableNavigationReply};
pub use text::SegmentFormat;
pub use text_ports::{
    AskedFormat, AskedSelection, AskedText, FlowQueries, FormatQueries, SelectionQueries,
    TextQueries,
};
