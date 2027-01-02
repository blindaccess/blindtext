//! Which window is prepared before its focus comes, and how much that helps.
//!
//! What the applications answer of a window is kept, so that its first focus is said sooner. A focus always
//! wins over a preparation: this piece only chooses the window, and the caller asks for it.

use std::fmt::Write as _;

use domain::{ObjectAddress, ReferenceObject, TextFixed};

/// Bytes of the title that the event of a window brings.
pub const TITLE_BYTES: usize = 256;

/// Something that happened to a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowEvent<'a> {
    Created,
    Activated {
        title: &'a str,
    },
    /// It is not in front any more, or it was closed.
    Left,
    Destroyed,
}

/// The last windows that were created or activated.
#[derive(Debug, Default)]
pub struct PreparedWindows {
    title: TextFixed<TITLE_BYTES>,
    activated: Option<ObjectAddress>,
    /// The last activated one, which its preparation does not consume.
    foreground: Option<ObjectAddress>,
    created: Option<ObjectAddress>,
}

impl PreparedWindows {
    /// Starts to read the events of a batch. A window that was created before is late to be prepared.
    pub const fn start_batch(&mut self) {
        self.created = None;
    }

    /// Follows a window. One may be created, activated and destroyed in the same batch.
    pub fn note(&mut self, window: ReferenceObject<'_>, event: WindowEvent<'_>) {
        let is_it = |known: &mut ObjectAddress| known.as_reference() == window;
        match event {
            WindowEvent::Created => self.created = address(window),
            WindowEvent::Activated { title } => {
                // The title of the event says the window before its object is known.
                self.title.clear();
                let _ = self.title.write_str(title);
                self.activated = address(window);
                self.foreground = self.activated;
            }
            WindowEvent::Left | WindowEvent::Destroyed => {
                if event == WindowEvent::Destroyed {
                    self.created.take_if(is_it);
                }
                self.foreground.take_if(is_it);
                self.activated.take_if(is_it);
            }
        }
    }

    /// Takes the window to prepare. A created one does not replace another that is being prepared.
    pub fn take_next(&mut self, is_preparing: bool) -> Option<ObjectAddress> {
        let created = self.created.take().filter(|_| !is_preparing);
        self.activated.take().or(created)
    }

    /// The window that this batch activated.
    #[must_use]
    pub const fn activated(&self) -> Option<&ObjectAddress> {
        self.activated.as_ref()
    }

    /// The window in front.
    #[must_use]
    pub const fn foreground(&self) -> Option<&ObjectAddress> {
        self.foreground.as_ref()
    }

    /// The title that the last activation brought.
    #[must_use]
    pub const fn title(&self) -> &TextFixed<TITLE_BYTES> {
        &self.title
    }
}

// Copy a window. One without a name, or whose name does not fit, is not prepared.
fn address(window: ReferenceObject<'_>) -> Option<ObjectAddress> {
    let is_named = !window.sender.is_empty() && !window.path.is_empty();
    ObjectAddress::from_reference(window).filter(|_| is_named)
}

/// A focus that has ended, to compare the ones with a prepared window with the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusTally {
    pub was_prepared: bool,
    /// Everything was said at once, without a second part.
    pub was_whole: bool,
}

/// The count of the focus in progress.
#[derive(Clone, Copy, Debug, Default)]
pub struct FocusCount {
    current: Option<FocusTally>,
    /// The last window that was prepared whole, until the next focus.
    prepared: Option<ObjectAddress>,
    /// The same one, while nobody knows the window of the focus in progress.
    unsettled: Option<ObjectAddress>,
}

impl FocusCount {
    /// A window has just been prepared whole.
    pub fn note_prepared(&mut self, window: Option<ObjectAddress>) {
        self.prepared = window;
    }

    /// A window was destroyed, so its preparation is of no use.
    pub fn forget(&mut self, window: ReferenceObject<'_>) {
        self.prepared
            .take_if(|known| known.as_reference() == window);
    }

    /// The focus in progress says its second part.
    pub const fn note_second(&mut self) {
        if let Some(current) = &mut self.current {
            current.was_whole = false;
        }
    }

    /// Starts another focus. Its window may not be known yet, and the one in front may still be another.
    pub fn open(&mut self, window: Option<&ObjectAddress>) {
        self.unsettled = self.prepared.take();
        self.current = Some(FocusTally {
            was_prepared: false,
            was_whole: true,
        });
        if window.is_some() {
            self.settle(window);
        }
    }

    /// Tells whether the window of the focus in progress is still to be known.
    #[must_use]
    pub const fn is_unsettled(&self) -> bool {
        self.unsettled.is_some()
    }

    /// The window of the focus in progress is known, or nobody will know it.
    pub fn settle(&mut self, window: Option<&ObjectAddress>) {
        let prepared = self.unsettled.take();
        if let Some(current) = &mut self.current {
            current.was_prepared = prepared.is_some() && prepared.as_ref() == window;
        }
    }

    /// Ends the focus in progress, if there is one.
    pub const fn close(&mut self) -> Option<FocusTally> {
        self.current.take()
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    const fn window(path: &str) -> ReferenceObject<'_> {
        ReferenceObject {
            sender: ":1.7",
            path,
        }
    }

    fn path(window: Option<&ObjectAddress>) -> Option<String> {
        window.map(|window| window.as_reference().path.to_owned())
    }

    const ACTIVATED: WindowEvent<'static> = WindowEvent::Activated { title: "Mail" };

    // The window in front goes first, and it is still in front after its preparation.
    #[test]
    fn an_activated_window_goes_before_a_created_one() {
        let mut windows = PreparedWindows::default();
        windows.start_batch();
        windows.note(window("/new"), WindowEvent::Created);
        windows.note(window("/mail"), ACTIVATED);
        assert_eq!(windows.title().as_str(), "Mail");
        assert_eq!(
            path(windows.take_next(true).as_ref()).as_deref(),
            Some("/mail")
        );
        assert!(windows.activated().is_none());
        assert_eq!(path(windows.foreground()).as_deref(), Some("/mail"));
        // the created one lost its turn
        assert!(windows.take_next(false).is_none());
    }

    // A created window is prepared only in its batch, and when nothing else is.
    #[test]
    fn a_created_window_waits_for_nobody() {
        let mut windows = PreparedWindows::default();
        for (is_preparing, expected) in [(false, Some("/new")), (true, None)] {
            windows.note(window("/new"), WindowEvent::Created);
            let next = path(windows.take_next(is_preparing).as_ref());
            assert_eq!(next.as_deref(), expected);
        }
        windows.note(window("/new"), WindowEvent::Created);
        windows.start_batch();
        assert!(windows.take_next(false).is_none());
    }

    // A dialog may open and close in the same batch, and another window goes on.
    #[test]
    fn a_window_that_has_gone_is_not_prepared() {
        let mut windows = PreparedWindows::default();
        windows.note(window("/new"), WindowEvent::Created);
        windows.note(window("/new"), ACTIVATED);
        windows.note(window("/other"), WindowEvent::Destroyed);
        assert!(windows.foreground().is_some());
        // one that only leaves the front may still be prepared as a new one
        windows.note(window("/new"), WindowEvent::Left);
        assert!(windows.foreground().is_none() && windows.activated().is_none());
        windows.note(window("/new"), WindowEvent::Destroyed);
        assert!(windows.take_next(false).is_none());
        // a window without a name says nothing of the one in front
        windows.note(window(""), ACTIVATED);
        assert!(windows.foreground().is_none());
    }

    // The preparation of a window says nothing of the focus in another one.
    #[test]
    fn a_preparation_is_of_its_window() {
        let [mail, notes] = ["/mail", "/notes"].map(|path| address(window(path)));
        for (front, is_gone, expected) in [
            (&mail, false, true),
            (&notes, false, false),
            (&None, false, false),
            (&mail, true, false),
        ] {
            let mut count = FocusCount::default();
            count.note_prepared(mail);
            count.forget(window("/notes"));
            if is_gone {
                count.forget(window("/mail"));
            }
            count.open(front.as_ref());
            assert_eq!(count.close().unwrap().was_prepared, expected);
            // and it is used once
            count.open(mail.as_ref());
            assert!(!count.close().unwrap().was_prepared);
        }
    }

    // The window of a focus may be known after it, and then its preparation is still its own or not.
    #[test]
    fn a_focus_waits_to_know_its_window() {
        let [mail, notes] = ["/mail", "/notes"].map(|path| address(window(path)));
        for (found, expected) in [(&mail, true), (&notes, false), (&None, false)] {
            let mut count = FocusCount::default();
            count.note_prepared(mail);
            count.open(None);
            assert!(count.is_unsettled());
            count.settle(found.as_ref());
            assert!(!count.is_unsettled());
            assert_eq!(count.close().unwrap().was_prepared, expected);
        }
    }

    // Only the focus that comes after a whole preparation counts as prepared.
    #[test]
    fn each_focus_is_counted_once() {
        let mut count = FocusCount::default();
        assert_eq!(count.close(), None);
        let front = address(window("/mail"));
        count.note_prepared(front);
        count.open(front.as_ref());
        count.note_second();
        let tally = |was_prepared, was_whole| {
            Some(FocusTally {
                was_prepared,
                was_whole,
            })
        };
        assert_eq!(count.close(), tally(true, false));
        assert_eq!(count.close(), None);
        count.open(front.as_ref());
        assert_eq!(count.close(), tally(false, true));
    }
}
