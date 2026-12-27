//! what priority each thing the reader says has (f11.018).
//!
//! Priority lives in one single place: the new focus and «dónde estoy» interrupt what is sounding;
//! the continuation of focus and the «decir todo» lines are queued; the notice of an activated
//! window and spoken notices replace, that is, take the place of what is waiting without cutting
//! what is sounding. Notifications queue behind what is already sounding.

use crate::Priority;

/// what the reader is saying.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClassAnnouncement {
    /// the first moment of a new focus.
    Focus,
    /// the full focus requested with the shortcut, or the cursor phrase.
    WhereIAm,
    /// the second moment of a focus.
    ContinuationFocus,
    /// a «decir todo» line.
    SayAll,
    /// New text from the focused terminal.
    OutputTerminal,
    /// the name of a window activated without focus.
    WindowWithoutFocus,
    /// a spoken notice from the reader itself.
    Notice,
    /// a desktop notification.
    Notification,
    /// a polite announcement from an application: it waits for what is being said (f20.035).
    AnnouncementPolite,
    /// an urgent announcement from an application: it cuts what is being said (f20.035).
    AnnouncementAssertive,
}

/// the priority of each class, in one single place.
#[must_use]
pub const fn priority_of(class_kind: ClassAnnouncement) -> Priority {
    match class_kind {
        ClassAnnouncement::Focus
        | ClassAnnouncement::WhereIAm
        | ClassAnnouncement::AnnouncementAssertive => Priority::Interrupt,
        ClassAnnouncement::ContinuationFocus
        | ClassAnnouncement::SayAll
        | ClassAnnouncement::OutputTerminal
        | ClassAnnouncement::Notification
        | ClassAnnouncement::AnnouncementPolite => Priority::Enqueue,
        ClassAnnouncement::WindowWithoutFocus | ClassAnnouncement::Notice => Priority::Replace,
    }
}

#[cfg(test)]
mod test_suite {
    use super::{ClassAnnouncement, priority_of};
    use crate::Priority;

    #[test]
    fn orienting_and_interrupting_commands_queue_but_continuations_do_not() {
        assert_eq!(priority_of(ClassAnnouncement::Focus), Priority::Interrupt);
        assert_eq!(
            priority_of(ClassAnnouncement::WhereIAm),
            Priority::Interrupt
        );
        assert_eq!(
            priority_of(ClassAnnouncement::ContinuationFocus),
            Priority::Enqueue
        );
        assert_eq!(priority_of(ClassAnnouncement::SayAll), Priority::Enqueue);
    }

    #[test]
    fn application_announcements_follow_their_politeness() {
        assert_eq!(
            priority_of(ClassAnnouncement::AnnouncementPolite),
            Priority::Enqueue
        );
        assert_eq!(
            priority_of(ClassAnnouncement::AnnouncementAssertive),
            Priority::Interrupt
        );
    }

    #[test]
    fn notices_replace_each_other_and_notifications_wait() {
        assert_eq!(
            priority_of(ClassAnnouncement::WindowWithoutFocus),
            Priority::Replace
        );
        assert_eq!(priority_of(ClassAnnouncement::Notice), Priority::Replace);
        assert_eq!(
            priority_of(ClassAnnouncement::Notification),
            Priority::Enqueue
        );
    }
}
