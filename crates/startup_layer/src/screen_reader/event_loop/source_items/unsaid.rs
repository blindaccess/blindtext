//! Announcements that wait for room in the voice, so that none of them is lost.

use std::collections::VecDeque;
use std::error::Error;
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

use domain::{ClassAnnouncement, ObjectId, Priority, object_current, priority_of};
use infrastructure_atspi::navigation_target::WebPlace;
use infrastructure_speech::ErrorEngineSpeech;

use super::super::ReaderLoop;
use super::NoticeText;

/// The neural voice takes four phrases, and a form can report many errors at once.
const CAPACITY: usize = 16;
/// Urgent announcements closer than this go one after another instead of cutting each other.
const TOGETHER: Duration = Duration::from_secs(1);
/// What a page said is not said after this while nobody can tell if the user is still in it.
const LONGEST_HOLD: Duration = Duration::from_secs(10);

/// What the voice could not take yet, in order. An urgent one goes first.
pub(in super::super) struct UnsaidAnnouncements {
    waiting: VecDeque<Unsaid>,
    /// When the last urgent one cut the voice, and the last key at that time.
    urgent: Option<(Instant, Option<u32>)>,
}

/// Where an announcement makes sense. It is not said anywhere else.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in super::super) enum Scope {
    Anywhere,
    Page(ObjectId),
    /// An application, by the mark of its name in the bus.
    Application(u64),
    /// The object that has the focus.
    Object(ObjectId),
    /// What was typed in the object that has the focus, while it is not a password.
    Echo(ObjectId),
    /// What was chosen last while this object has the focus, such as a page tab.
    Choice(ObjectId),
    /// A window without a focus, until something takes it.
    Window(ObjectId),
    /// That nobody knows what has the focus, until something takes it.
    UnknownFocus,
    /// The switcher of the desktop, while it is open.
    Switcher,
    /// A notice of the reader about itself, which is said only once. No key silences it.
    Reader,
    /// That the shortcuts do not work, until the keyboard comes back.
    Keyboard,
}

/// Where the user is now.
#[derive(Clone, Copy)]
struct Here {
    place: WebPlace,
    application: Scope,
    focus: Option<ObjectId>,
    /// The focus, if what is typed in it can be said.
    public_focus: Option<ObjectId>,
}

impl Scope {
    pub(in super::super) fn of_application(sender: &str) -> Self {
        let mut hasher = DefaultHasher::new();
        sender.hash(&mut hasher);
        Self::Application(hasher.finish())
    }

    // Tell whether the notice still matters after another key.
    const fn outlives_a_key(self) -> bool {
        matches!(self, Self::Reader | Self::Keyboard)
    }
}

#[derive(Clone, Copy)]
struct Unsaid {
    phrase: NoticeText,
    class_kind: ClassAnnouncement,
    /// The last key when it was announced; a later one silences it.
    key: Option<u32>,
    scope: Scope,
    since: Instant,
}

impl Unsaid {
    // Tell whether no later key has silenced it.
    fn is_current(&self, key: Option<u32>) -> bool {
        self.key == key || self.scope.outlives_a_key()
    }
}

impl Default for UnsaidAnnouncements {
    // Reserve the memory before the first announcement.
    fn default() -> Self {
        Self {
            waiting: VecDeque::with_capacity(CAPACITY),
            urgent: None,
        }
    }
}

impl UnsaidAnnouncements {
    // Let only the first of several urgent announcements cut the voice, also if it still waits.
    fn paced(
        &self,
        class_kind: ClassAnnouncement,
        now: Instant,
        key: Option<u32>,
    ) -> ClassAnnouncement {
        if class_kind != ClassAnnouncement::AnnouncementAssertive {
            return class_kind;
        }
        let together = |(when, cause)| cause == key && now.duration_since(when) < TOGETHER;
        let is_first = |unsaid: &Unsaid| unsaid.class_kind == class_kind && unsaid.key == key;
        if self.urgent.is_some_and(together) || self.waiting.front().is_some_and(is_first) {
            return ClassAnnouncement::AnnouncementPolite;
        }
        class_kind
    }

    // Note that the voice took an announcement.
    fn note_taken(&mut self, class_kind: ClassAnnouncement, now: Instant, key: Option<u32>) {
        if class_kind == ClassAnnouncement::AnnouncementAssertive {
            self.urgent = Some((now, key));
        }
    }

    // Keep one announcement, unless too many wait already. An urgent one takes the first place.
    fn keep(
        &mut self,
        phrase: &str,
        class_kind: ClassAnnouncement,
        (key, scope): (Option<u32>, Scope),
    ) -> bool {
        let is_urgent = class_kind == ClassAnnouncement::AnnouncementAssertive;
        if self.waiting.len() >= CAPACITY {
            if !is_urgent {
                return false;
            }
            // what the reader says only once is not left out for it
            let is_repeated = |unsaid: &Unsaid| !unsaid.scope.outlives_a_key();
            let Some(last) = self.waiting.iter().rposition(is_repeated) else {
                return false;
            };
            self.waiting.remove(last);
        }
        let mut text = NoticeText::new_item();
        let _ = text.write_str(phrase);
        text.drop_cut_word();
        let unsaid = Unsaid {
            phrase: text,
            class_kind,
            key,
            scope,
            since: Instant::now(),
        };
        if is_urgent {
            self.waiting.push_front(unsaid);
        } else {
            self.waiting.push_back(unsaid);
        }
        true
    }

    // Leave what other pages and applications wanted to say, once the focus is known to be in this
    // one or in none.
    fn stay_in(&mut self, here: Here, now: Instant) {
        let is_here = |scope, since| match (scope, here.place) {
            (
                Scope::Anywhere
                | Scope::Window(_)
                | Scope::UnknownFocus
                | Scope::Switcher
                | Scope::Reader
                | Scope::Keyboard,
                _,
            ) => true,
            (Scope::Object(object) | Scope::Choice(object), _) => here.focus == Some(object),
            (Scope::Echo(object), _) => here.public_focus == Some(object),
            (Scope::Page(_), WebPlace::Unknown) => {
                now.saturating_duration_since(since) < LONGEST_HOLD
            }
            (Scope::Page(page), WebPlace::Inside(document)) => page == document,
            (Scope::Page(_), WebPlace::Outside) => false,
            (Scope::Application(_), _) => scope == here.application,
        };
        self.waiting
            .retain(|unsaid| is_here(unsaid.scope, unsaid.since));
    }

    /// Leaves what waited in a place that is over.
    pub(in super::super) fn leave(&mut self, scope: Scope) {
        self.waiting.retain(|unsaid| unsaid.scope != scope);
    }

    /// Leaves the choice that waited, because there is another one.
    pub(in super::super) fn leave_choices(&mut self) {
        self.waiting
            .retain(|unsaid| !matches!(unsaid.scope, Scope::Choice(_)));
    }

    /// Leaves the windows that waited, or only the ones that are not in front any more.
    pub(in super::super) fn leave_windows(&mut self, is_in_front: impl Fn(ObjectId) -> bool) {
        self.waiting
            .retain(|unsaid| !matches!(unsaid.scope, Scope::Window(id) if !is_in_front(id)));
    }

    // Tell whether something waits in a place, so that what comes later goes after it.
    pub(in super::super) fn waits_in(&self, scope: Scope) -> bool {
        self.waiting.iter().any(|unsaid| unsaid.scope == scope)
    }

    pub(in super::super) fn leave_all(&mut self) {
        self.waiting.clear();
    }

    /// Tells whether something still waits for the voice.
    pub(in super::super) fn is_waiting(&self) -> bool {
        !self.waiting.is_empty()
    }

    // Tell whether one more can wait.
    pub(in super::super) fn has_room(&self) -> bool {
        self.waiting.len() < CAPACITY
    }

    // Take the first one that can be said now. What a page says waits until the page is known.
    fn take_next(&mut self, key: Option<u32>, place: WebPlace) -> Option<Unsaid> {
        self.waiting.retain(|unsaid| unsaid.is_current(key));
        let is_held =
            |unsaid: &Unsaid| matches!((unsaid.scope, place), (Scope::Page(_), WebPlace::Unknown));
        let index = self.waiting.iter().position(|unsaid| !is_held(unsaid))?;
        self.waiting.remove(index)
    }

    // Look at the next one, after forgetting those that a later key has silenced.
    fn next(&mut self, key: Option<u32>) -> Option<Unsaid> {
        self.waiting.retain(|unsaid| unsaid.is_current(key));
        self.waiting.front().copied()
    }
}

impl ReaderLoop {
    /// sends an announcement to the voice with its class and notes it in the journal.
    pub(in crate::screen_reader::event_loop) fn speak_announcement(
        &mut self,
        phrase: &str,
        class_kind: ClassAnnouncement,
    ) -> Result<(), Box<dyn Error>> {
        self.speak_in(Scope::Anywhere, phrase, class_kind)
            .map(|_| ())
    }

    // Give an announcement to the voice, or keep it until there is room while the user stays where it
    // makes sense. Tells whether it was not lost.
    pub(in super::super) fn speak_in(
        &mut self,
        scope: Scope,
        phrase: &str,
        class_kind: ClassAnnouncement,
    ) -> Result<bool, Box<dyn Error>> {
        // the reader is closing, and its last phrase is the one that says so
        if self.commands.exit_request.is_some() {
            return Ok(true);
        }
        let key = self.origin_state.last_key().map(|key| key.cause);
        let unsaid = &mut self.announcement.unsaid;
        let class_kind = unsaid.paced(class_kind, Instant::now(), key);
        // An earlier announcement still waits, or an answer does, so this one goes after it.
        let waits = priority_of(class_kind) == Priority::Enqueue
            && (unsaid.next(key).is_some() || self.announcement.refused.is_some());
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        let taken = !waits && self.send_announcement(phrase, class_kind, cause)?;
        let unsaid = &mut self.announcement.unsaid;
        if taken {
            unsaid.note_taken(class_kind, Instant::now(), key);
            return Ok(true);
        }
        let is_kept = unsaid.keep(phrase, class_kind, (key, scope));
        self.counters.rejections_queue += u32::from(!is_kept);
        Ok(is_kept)
    }

    /// Keeps a notice that the voice has refused for when there is room.
    pub(in super::super) fn keep_unsaid(&mut self, scope: Scope, phrase: &str) {
        let class_kind = if matches!(scope, Scope::Window(_)) {
            ClassAnnouncement::WindowWithoutFocus
        } else {
            ClassAnnouncement::Notice
        };
        self.keep_unsaid_as(class_kind, scope, phrase);
    }

    /// Keeps a notice of the reader, which goes after what is being said.
    pub(in super::super) fn keep_unsaid_notice(&mut self, scope: Scope, phrase: &str) {
        self.keep_unsaid_as(ClassAnnouncement::AnnouncementPolite, scope, phrase);
    }

    fn keep_unsaid_as(&mut self, class_kind: ClassAnnouncement, scope: Scope, phrase: &str) {
        let key = self.origin_state.last_key().map(|key| key.cause);
        let unsaid = &mut self.announcement.unsaid;
        let is_kept = unsaid.keep(phrase, class_kind, (key, scope));
        self.counters.rejections_queue += u32::from(!is_kept);
    }

    // Tell whether a window that waits to be said is still there and nobody has left it.
    fn is_window_shown(&self, window: ObjectId) -> bool {
        let view = self.live.service_ref().mirror().accessible_object(window);
        !self.announcement.was_left(window) && view.is_some_and(|view| object_current(view.states))
    }

    /// Give the voice what it had no room for.
    pub(super) fn advance_unsaid(&mut self) -> Result<(), Box<dyn Error>> {
        // the last answer goes first
        if self.announcement.unsaid.waiting.is_empty() || self.announcement.refused.is_some() {
            return Ok(());
        }
        let key = self.origin_state.last_key().map(|key| key.cause);
        let place = self.page_of_focus();
        let here = Here {
            place,
            application: Scope::of_application(self.bus.as_str()),
            focus: self.focus_current(),
            public_focus: self.focus_current().filter(|_| self.is_focus_public()),
        };
        // an empty queue reserves nothing, and this is done in every turn while something waits
        let mut unsaid = UnsaidAnnouncements {
            waiting: std::mem::take(&mut self.announcement.unsaid.waiting),
            urgent: None,
        };
        unsaid.leave_windows(|window| self.is_window_shown(window));
        unsaid.stay_in(here, Instant::now());
        self.announcement.unsaid.waiting = unsaid.waiting;
        while let Some(unsaid) = self.announcement.unsaid.take_next(key, place) {
            if !self.send_announcement(unsaid.phrase.as_str(), unsaid.class_kind, 0)? {
                self.announcement.unsaid.waiting.push_front(unsaid);
                break;
            }
            let queue = &mut self.announcement.unsaid;
            queue.note_taken(unsaid.class_kind, Instant::now(), key);
        }
        Ok(())
    }

    // Leave what the pages of a lost connection wanted to say.
    pub(super) fn discard_unsaid_of_pages(&mut self) {
        let waiting = &mut self.announcement.unsaid.waiting;
        waiting.retain(|unsaid| unsaid.scope == Scope::Anywhere || unsaid.scope.outlives_a_key());
    }

    // Tell whether the voice took the phrase; only a full queue leaves it for later.
    fn send_announcement(
        &mut self,
        phrase: &str,
        class_kind: ClassAnnouncement,
        cause: u32,
    ) -> Result<bool, Box<dyn Error>> {
        self.voice.assign_cause(cause);
        match super::super::super::speech_output::announce(&mut self.voice, phrase, class_kind) {
            Ok(()) => {
                self.journal.note(cause, phrase);
                self.last_order = Instant::now();
            }
            Err(ErrorEngineSpeech::QueueFull) => return Ok(false),
            Err(ErrorEngineSpeech::TextLong | ErrorEngineSpeech::TextWithNul) => {
                self.counters.declined_items += 1;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(true)
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn announcements_wait_in_order_until_a_key_silences_them() {
        let mut unsaid = UnsaidAnnouncements::default();
        let polite = ClassAnnouncement::AnnouncementPolite;
        assert!(unsaid.keep("Uno.", polite, (Some(1), Scope::Anywhere)));
        assert!(unsaid.keep("Dos.", polite, (Some(1), Scope::Anywhere)));
        assert_eq!(unsaid.next(Some(1)).unwrap().phrase.as_str(), "Uno.");
        unsaid.waiting.pop_front();
        assert_eq!(unsaid.next(Some(1)).unwrap().phrase.as_str(), "Dos.");
        assert!(unsaid.next(Some(2)).is_none());
        assert!(unsaid.next(Some(1)).is_none());
    }

    #[test]
    fn urgent_announcements_that_arrive_together_do_not_cut_each_other() {
        let mut unsaid = UnsaidAnnouncements::default();
        let (urgent, polite) = (
            ClassAnnouncement::AnnouncementAssertive,
            ClassAnnouncement::AnnouncementPolite,
        );
        let start = Instant::now();
        assert_eq!(unsaid.paced(urgent, start, Some(1)), urgent);
        // nothing has been cut until the voice takes one
        assert_eq!(unsaid.paced(urgent, start, Some(1)), urgent);
        unsaid.note_taken(urgent, start, Some(1));
        let soon = start + Duration::from_millis(300);
        assert_eq!(unsaid.paced(urgent, soon, Some(1)), polite);
        assert_eq!(unsaid.paced(polite, soon, Some(1)), polite);
        assert_eq!(unsaid.paced(urgent, soon, Some(2)), urgent);
        let later = start + Duration::from_secs(3);
        assert_eq!(unsaid.paced(urgent, later, Some(2)), urgent);
    }

    // The only notice that the shortcuts do not work outlives a key, until the keyboard comes back.
    #[test]
    fn a_notice_of_the_reader_is_not_silenced_by_a_key() {
        let mut unsaid = UnsaidAnnouncements::default();
        let polite = ClassAnnouncement::AnnouncementPolite;
        for (phrase, scope) in [
            ("Page.", Scope::Anywhere),
            ("No shortcuts.", Scope::Keyboard),
            ("No real time.", Scope::Reader),
        ] {
            assert!(unsaid.keep(phrase, polite, (Some(1), scope)));
        }
        assert_eq!(
            unsaid.next(Some(2)).unwrap().phrase.as_str(),
            "No shortcuts."
        );
        unsaid.leave(Scope::Keyboard);
        let next = unsaid.take_next(Some(3), WebPlace::Outside).unwrap();
        assert_eq!(next.phrase.as_str(), "No real time.");
        assert!(!unsaid.is_waiting());
    }

    // The title of a page tab is of no use in another control, or after another tab.
    #[test]
    fn a_choice_waits_only_for_its_focus() {
        let mut unsaid = UnsaidAnnouncements::default();
        let class_kind = ClassAnnouncement::Focus;
        let focus = ObjectId::new_item(1).unwrap();
        let here = |focus| Here {
            place: WebPlace::Outside,
            application: Scope::of_application(":1.7"),
            focus,
            public_focus: focus,
        };
        let title = |unsaid: &mut UnsaidAnnouncements, text| {
            unsaid.leave_choices();
            assert!(unsaid.keep(text, class_kind, (Some(1), Scope::Choice(focus))));
        };
        title(&mut unsaid, "News");
        title(&mut unsaid, "Mail");
        unsaid.stay_in(here(Some(focus)), Instant::now());
        let next = unsaid.take_next(Some(1), WebPlace::Outside).unwrap();
        assert_eq!(next.phrase.as_str(), "Mail");
        assert!(!unsaid.is_waiting());
        for other in [None, ObjectId::new_item(2)] {
            title(&mut unsaid, "Mail");
            unsaid.stay_in(here(other), Instant::now());
            assert!(!unsaid.is_waiting());
        }
    }

    // With a full voice the urgent one waits too, before the others, and the next one follows it.
    #[test]
    fn an_urgent_announcement_waits_in_the_first_place() {
        let mut unsaid = UnsaidAnnouncements::default();
        let (urgent, polite) = (
            ClassAnnouncement::AnnouncementAssertive,
            ClassAnnouncement::AnnouncementPolite,
        );
        assert!(unsaid.keep("Later.", polite, (None, Scope::Anywhere)));
        assert!(unsaid.keep("Fire.", urgent, (None, Scope::Anywhere)));
        let now = Instant::now();
        assert_eq!(unsaid.paced(urgent, now, None), polite);
        assert!(unsaid.keep("Water.", polite, (None, Scope::Anywhere)));
        let order: Vec<_> = unsaid.waiting.iter().map(|unsaid| unsaid.phrase).collect();
        let order: Vec<_> = order.iter().map(NoticeText::as_str).collect();
        assert_eq!(order, ["Fire.", "Later.", "Water."]);
    }

    // What a page or an application could not say is not said once the user is in another one, nor
    // while nobody knows where the user is.
    #[test]
    fn what_waits_is_only_said_in_its_place() {
        let page = |id| ObjectId::new_item(id).unwrap();
        let polite = ClassAnnouncement::AnnouncementPolite;
        let own = Scope::of_application(":1.7");
        let said = |place, application| {
            let mut unsaid = UnsaidAnnouncements::default();
            for (phrase, scope) in [
                ("Page.", Scope::Page(page(1))),
                ("Bar.", own),
                ("Desktop.", Scope::Anywhere),
            ] {
                assert!(unsaid.keep(phrase, polite, (None, scope)));
            }
            let focus = None;
            let here = Here {
                place,
                application,
                focus,
                public_focus: focus,
            };
            unsaid.stay_in(here, Instant::now());
            let taken = std::iter::from_fn(|| unsaid.take_next(None, place));
            let taken: Vec<_> = taken.map(|unsaid| unsaid.phrase).collect();
            let phrases = taken.iter().map(NoticeText::as_str).collect::<Vec<_>>();
            (phrases.join(" "), unsaid.waiting.len())
        };
        let other = Scope::of_application(":1.8");
        for (place, application, expected, held) in [
            (WebPlace::Inside(page(1)), own, "Page. Bar. Desktop.", 0),
            (WebPlace::Unknown, own, "Bar. Desktop.", 1),
            (WebPlace::Inside(page(2)), own, "Bar. Desktop.", 0),
            (WebPlace::Outside, other, "Desktop.", 0),
        ] {
            assert_eq!(said(place, application), (expected.to_owned(), held));
        }
        // nobody waits for ever to know where the user is
        let mut unsaid = UnsaidAnnouncements::default();
        assert!(unsaid.keep("Page.", polite, (None, Scope::Page(page(1)))));
        for (after, held) in [(LONGEST_HOLD / 2, 1), (LONGEST_HOLD * 2, 0)] {
            let here = Here {
                place: WebPlace::Unknown,
                application: own,
                focus: None,
                public_focus: None,
            };
            unsaid.stay_in(here, Instant::now() + after);
            assert_eq!(unsaid.waiting.len(), held);
        }
    }

    // What belongs to a control, to a window or to the switcher goes away with it.
    #[test]
    fn what_waits_goes_away_with_its_owner() {
        let object = |id| ObjectId::new_item(id).unwrap();
        let class = ClassAnnouncement::ContinuationFocus;
        let mut unsaid = UnsaidAnnouncements::default();
        for scope in [
            Scope::Object(object(1)),
            Scope::Window(object(2)),
            Scope::Switcher,
        ] {
            assert!(unsaid.keep("Text.", class, (None, scope)));
        }
        let here = |id| Here {
            place: WebPlace::Outside,
            application: Scope::of_application(":1.7"),
            focus: Some(object(id)),
            public_focus: Some(object(id)),
        };
        unsaid.stay_in(here(1), Instant::now());
        assert_eq!(unsaid.waiting.len(), 3);
        unsaid.stay_in(here(9), Instant::now());
        unsaid.leave_windows(|window| window != object(2));
        unsaid.leave(Scope::Switcher);
        assert!(!unsaid.is_waiting());
    }

    // A letter that waits is not said once its field may be a password, although it keeps the focus.
    #[test]
    fn an_echo_waits_only_while_its_field_is_public() {
        let field = ObjectId::new_item(1).unwrap();
        let polite = ClassAnnouncement::AnnouncementPolite;
        for (public_focus, expected) in [(Some(field), 2), (None, 1)] {
            let mut unsaid = UnsaidAnnouncements::default();
            for scope in [Scope::Echo(field), Scope::Object(field)] {
                assert!(unsaid.keep("a", polite, (None, scope)));
            }
            let here = Here {
                place: WebPlace::Outside,
                application: Scope::of_application(":1.7"),
                focus: Some(field),
                public_focus,
            };
            unsaid.stay_in(here, Instant::now());
            assert_eq!(unsaid.waiting.len(), expected);
        }
    }

    // An urgent notice takes the place of another one, and not of the only one about the keyboard.
    #[test]
    fn an_urgent_notice_does_not_take_the_place_of_the_keyboard() {
        let mut unsaid = UnsaidAnnouncements::default();
        let (polite, urgent) = (
            ClassAnnouncement::AnnouncementPolite,
            ClassAnnouncement::AnnouncementAssertive,
        );
        for _ in 1..CAPACITY {
            assert!(unsaid.keep("Aviso.", polite, (None, Scope::Anywhere)));
        }
        assert!(unsaid.keep("Sin atajos.", polite, (None, Scope::Keyboard)));
        assert!(unsaid.keep("Fuego.", urgent, (None, Scope::Anywhere)));
        assert_eq!(unsaid.waiting.len(), CAPACITY);
        assert_eq!(unsaid.waiting[0].phrase.as_str(), "Fuego.");
        assert!(unsaid.waits_in(Scope::Keyboard));
    }

    #[test]
    fn a_flood_is_limited() {
        let mut unsaid = UnsaidAnnouncements::default();
        for _ in 0..CAPACITY {
            assert!(unsaid.keep(
                "Aviso.",
                ClassAnnouncement::Notification,
                (None, Scope::Anywhere)
            ));
        }
        assert!(!unsaid.keep(
            "Aviso.",
            ClassAnnouncement::Notification,
            (None, Scope::Anywhere)
        ));
        // but an urgent one always has a place
        let urgent = ClassAnnouncement::AnnouncementAssertive;
        assert!(unsaid.keep("Fire.", urgent, (None, Scope::Anywhere)));
        assert_eq!(unsaid.waiting.len(), CAPACITY);
    }
}
