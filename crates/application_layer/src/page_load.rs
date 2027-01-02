//! Whether the end of a load is told: once for each page, and only in the one that has the focus.

mod deferred;

use std::time::Instant;

use accessible_mirror::navigation_target::LoadPlace;
use domain::{ObjectId, ReferenceObject};

use deferred::DeferredLoads;

/// What a page tells of its load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadChange {
    Ended,
    Restarted,
    Stopped,
}

/// How far the notice of the page has gone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum LoadNotice {
    #[default]
    Pending,
    Summarizing,
    Announced,
    Left,
}

/// The load of the page of the user, and the ends that came before the focus.
#[derive(Debug, Default)]
pub struct PageLoad {
    document: Option<ObjectId>,
    notice: LoadNotice,
    /// The recent ends of loads, until the focus is in one of their pages.
    deferred: DeferredLoads,
}

impl PageLoad {
    /// Keeps the ends of the pages that do not have the focus. Without room for all of them, `place`
    /// tells which ones are only parts of a page.
    pub fn defer_others<'a>(
        &mut self,
        changes: impl Iterator<Item = (ReferenceObject<'a>, LoadChange)>,
        focused: Option<(&str, &str)>,
        place: impl Fn(ReferenceObject<'_>) -> LoadPlace,
        now: Instant,
    ) {
        self.deferred.expire(now);
        for (origin, change) in changes {
            let has_ended =
                change == LoadChange::Ended && focused != Some((origin.sender, origin.path));
            self.deferred.note(origin, has_ended, now, &place);
        }
    }

    /// Takes the changes of a batch. Tells whether the page of the focus ended its load and nobody has
    /// said it. Without a page in the focus, the one that was said is followed and its end is deferred.
    pub fn follow(
        &mut self,
        changes: impl Iterator<Item = (ObjectId, LoadChange)>,
        focused: Option<ObjectId>,
    ) -> bool {
        if focused.is_some() && self.document != focused {
            self.document = focused;
            self.notice = LoadNotice::Pending;
        }
        let mut has_ended = false;
        for (_, change) in changes.filter(|(id, _)| self.document == Some(*id)) {
            match change {
                LoadChange::Ended => {
                    has_ended = focused.is_some() && self.notice == LoadNotice::Pending;
                }
                LoadChange::Restarted => {
                    self.notice = LoadNotice::Pending;
                    has_ended = false;
                }
                LoadChange::Stopped => {
                    self.notice = LoadNotice::Left;
                    has_ended = false;
                }
            }
        }
        has_ended
    }

    /// Tells whether some end waits for the focus.
    pub fn has_deferred(&mut self, now: Instant) -> bool {
        self.deferred.expire(now);
        !self.deferred.is_empty()
    }

    /// Takes the end of the page that has just got the focus. Tells whether it has to be said.
    pub fn meet_page(
        &mut self,
        document: ObjectId,
        (sender, path): (&str, &str),
        now: Instant,
    ) -> bool {
        self.deferred.take(sender, path, now)
            && self.follow(
                std::iter::once((document, LoadChange::Ended)),
                Some(document),
            )
    }

    /// The end of the load was said.
    pub const fn note_announced(&mut self) {
        self.notice = LoadNotice::Announced;
    }

    /// Tells whether the end of the load was said and the page has not changed since.
    #[must_use]
    pub fn is_announced(&self) -> bool {
        self.notice == LoadNotice::Announced
    }

    /// Tells whether this is the page whose load is followed.
    #[must_use]
    pub fn is_of(&self, document: ObjectId) -> bool {
        self.document == Some(document)
    }

    /// The structure of the page was asked, to say it with the notice, or it came and is going to be said.
    pub const fn await_summary(&mut self, is_awaited: bool) {
        self.notice = if is_awaited {
            LoadNotice::Summarizing
        } else {
            LoadNotice::Pending
        };
    }

    /// Nobody waits for the summary any more. What was already said stays as it was.
    pub fn leave_summary(&mut self) {
        if self.notice == LoadNotice::Summarizing {
            self.notice = LoadNotice::Left;
        }
    }

    /// Tells whether the summary of this page is still awaited.
    #[must_use]
    pub fn is_summarizing(&self, document: ObjectId) -> bool {
        self.notice == LoadNotice::Summarizing && self.document == Some(document)
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    const PAGE: Option<ObjectId> = ObjectId::new(1);
    const OTHER: Option<ObjectId> = ObjectId::new(2);

    // Follow the changes of one object with the focus in the page, or nowhere.
    fn follow(
        load: &mut PageLoad,
        object: Option<ObjectId>,
        changes: &[LoadChange],
        focus: Option<ObjectId>,
    ) -> bool {
        let object = object.unwrap();
        load.follow(changes.iter().map(|change| (object, *change)), focus)
    }

    #[test]
    fn restart_enables_notice_and_cancel_discards_late_completion() {
        use LoadChange::{Ended, Restarted, Stopped};
        let mut load = PageLoad::default();
        assert!(!follow(&mut load, OTHER, &[Ended], PAGE));
        assert!(follow(&mut load, PAGE, &[Ended], PAGE));
        load.note_announced();
        assert!(!follow(&mut load, PAGE, &[Ended], PAGE));
        let stopped = [Restarted, Ended, Stopped, Ended];
        assert!(!follow(&mut load, PAGE, &stopped, PAGE));
        assert!(!follow(&mut load, PAGE, &[Ended], PAGE));
        assert!(follow(&mut load, PAGE, &[Restarted, Ended], PAGE));
    }

    // The page that was said loads again while the focus is nowhere, and ends before or after it
    // comes back.
    #[test]
    fn a_page_that_loads_again_without_focus_is_said_again() {
        use LoadChange::{Ended, Restarted, Stopped};
        let mut load = PageLoad::default();
        assert!(follow(&mut load, PAGE, &[Ended], PAGE));
        load.note_announced();
        follow(&mut load, OTHER, &[Restarted], None);
        assert!(!follow(&mut load, PAGE, &[Ended], None));
        assert!(!follow(&mut load, PAGE, &[Ended], PAGE));
        assert!(load.is_announced());
        follow(&mut load, PAGE, &[Restarted], None);
        assert!(!load.is_announced());
        assert!(!follow(&mut load, PAGE, &[Ended], None));
        assert!(follow(&mut load, PAGE, &[Ended], PAGE));
        follow(&mut load, PAGE, &[Stopped], None);
        assert!(!follow(&mut load, PAGE, &[Ended], PAGE));
    }

    // The end that came before the focus is said when the focus enters its page, and only once.
    #[test]
    fn an_end_waits_for_the_focus() {
        let now = Instant::now();
        let place = (":1.5", "/page");
        let origin = ReferenceObject {
            sender: place.0,
            path: place.1,
        };
        let page = PAGE.unwrap();
        let mut load = PageLoad::default();
        for (focused, waits) in [(Some(place), false), (None, true)] {
            let changes = std::iter::once((origin, LoadChange::Ended));
            load.defer_others(changes, focused, |_| LoadPlace::Page, now);
            assert_eq!(load.has_deferred(now), waits);
        }
        assert!(load.meet_page(page, place, now));
        load.note_announced();
        assert!(!load.meet_page(page, place, now));
    }

    // A summary that nobody waits for does not undo a notice that was already said.
    #[test]
    fn a_summary_belongs_to_its_page() {
        let mut load = PageLoad::default();
        assert!(follow(&mut load, PAGE, &[LoadChange::Ended], PAGE));
        load.await_summary(true);
        assert!(load.is_summarizing(PAGE.unwrap()));
        assert!(!load.is_summarizing(OTHER.unwrap()));
        load.leave_summary();
        assert!(!follow(&mut load, PAGE, &[LoadChange::Ended], PAGE));
        load.note_announced();
        load.leave_summary();
        assert!(load.is_announced());
    }
}
