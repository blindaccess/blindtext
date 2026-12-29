//! What happens to the connection with the applications.

/// what happened to the accessibility bus. it is what the application layer must announce with
/// voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeBus {
    /// the connection was lost: the mirror is out of date and no events arrive until reconnection.
    Lost,
    /// it reconnected: the mirror was emptied and the applications are rediscovered.
    Reconnected,
}
