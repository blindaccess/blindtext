//! The notices of the desktop: which one is asked first, and the last ones to read them again.

mod history;
mod waiting;

pub use history::{HistoryMove, NotificationEntry, NotificationHistory, NotificationText};
pub use waiting::{WaitingNotice, WaitingNotices};
