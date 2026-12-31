//! What waits for room in the voice, so that nothing is lost and nothing is said out of its place.
//!
//! This piece only decides. Who the user is with, the last key and the time come as arguments, and the
//! voice is of the caller.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

use domain::{ClassAnnouncement, ObjectId, Priority, TextFixed, WebPlace, priority_of};

use crate::live_regions::PhraseSources;

/// Room for what an application says by itself, such as a chat reply of several lines.
pub type NoticeText = TextFixed<1_024>;

/// The neural voice takes four phrases, and a form can report many errors at once.
const CAPACITY: usize = 16;
/// Urgent phrases closer than this go one after another instead of cutting each other.
const TOGETHER: Duration = Duration::from_secs(1);
/// What a page said is not said after this while nobody can tell if the user is still in it.
const LONGEST_HOLD: Duration = Duration::from_secs(10);

/// What the voice could not take yet, in order. An urgent one goes first.
pub struct WaitingSpeech {
    waiting: VecDeque<WaitingPhrase>,
    /// When the last urgent one cut the voice, and the last key at that time.
    urgent: Option<(Instant, Option<u32>)>,
}

/// Where a phrase makes sense. It is not said anywhere else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Anywhere,
    Page(ObjectId),
    /// What a live region of a page said, while the objects that have its words are public.
    Region {
        page: ObjectId,
        sources: PhraseSources,
    },
    /// An application, by the mark of its name in the bus.
    Application(u64),
    /// The object that has the focus.
    Object(ObjectId),
    /// What was typed or read in the object that has the focus, while it is not a password.
    Echo(ObjectId),
    /// What another object wrote inside the focus, while neither of them is a password.
    Written {
        focus: ObjectId,
        source: ObjectId,
    },
    /// What an object announced by itself, wherever the user is, while it is not a password.
    Told(ObjectId),
    /// The title of a document that finished loading, while the focus is in it.
    Document(ObjectId),
    /// What an object of an application shows, while the user is in its window.
    Shown(ObjectId),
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
#[derive(Clone, Copy, Debug)]
pub struct UserPlace {
    pub web: WebPlace,
    pub application: Scope,
    pub focus: Option<ObjectId>,
    /// The focus, if what is typed in it can be said.
    pub public_focus: Option<ObjectId>,
}

impl Scope {
    /// The application with this name in the bus.
    #[must_use]
    pub fn of_application(sender: &str) -> Self {
        let mut hasher = DefaultHasher::new();
        sender.hash(&mut hasher);
        Self::Application(hasher.finish())
    }

    /// Tells whether the notice still matters after another key.
    #[must_use]
    pub const fn outlives_a_key(self) -> bool {
        matches!(self, Self::Reader | Self::Keyboard)
    }

    // Tell whether what was said since then still makes sense where the user is.
    fn is_in(self, place: &UserPlace, since: Instant, now: Instant) -> bool {
        match (self, place.web) {
            (
                Self::Anywhere
                | Self::Told(_)
                | Self::Document(_)
                | Self::Shown(_)
                | Self::Window(_)
                | Self::UnknownFocus
                | Self::Switcher
                | Self::Reader
                | Self::Keyboard,
                _,
            ) => true,
            (Self::Object(object) | Self::Choice(object), _) => place.focus == Some(object),
            (Self::Echo(focus) | Self::Written { focus, .. }, _) => {
                place.public_focus == Some(focus)
            }
            (Self::Page(_) | Self::Region { .. }, WebPlace::Unknown) => {
                now.saturating_duration_since(since) < LONGEST_HOLD
            }
            (Self::Page(page) | Self::Region { page, .. }, WebPlace::Inside(document)) => {
                page == document
            }
            (Self::Page(_) | Self::Region { .. }, WebPlace::Outside) => false,
            (Self::Application(_), _) => self == place.application,
        }
    }
}

/// A phrase that waits, with what is needed to know if it still matters.
#[derive(Clone, Copy, Debug)]
pub struct WaitingPhrase {
    pub text: NoticeText,
    pub class_kind: ClassAnnouncement,
    /// The last key when it was announced; a later one silences it.
    key: Option<u32>,
    scope: Scope,
    since: Instant,
}

impl WaitingPhrase {
    // Tell whether no later key has silenced it.
    fn is_current(&self, key: Option<u32>) -> bool {
        self.key == key || self.scope.outlives_a_key()
    }
}

/// How a new phrase goes to the voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Admission {
    pub class_kind: ClassAnnouncement,
    /// False when something from before still waits, so this one goes after it.
    pub goes_now: bool,
}

/// How much of the room for what waits is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Occupancy {
    Empty,
    Partial,
    Full,
}

impl Default for WaitingSpeech {
    // Reserve the memory before the first phrase.
    fn default() -> Self {
        Self {
            waiting: VecDeque::with_capacity(CAPACITY),
            urgent: None,
        }
    }
}

impl WaitingSpeech {
    /// Decides how a new phrase goes to the voice. An answer that waits goes before it.
    pub fn admit(
        &mut self,
        class_kind: ClassAnnouncement,
        key: Option<u32>,
        now: Instant,
        answer_waits: bool,
    ) -> Admission {
        let class_kind = self.paced(class_kind, now, key);
        let is_queued = priority_of(class_kind) == Priority::Enqueue;
        Admission {
            class_kind,
            goes_now: !(is_queued && (self.has_current(key) || answer_waits)),
        }
    }

    // Let only the first of several urgent phrases cut the voice, also if it still waits.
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
        let is_first =
            |phrase: &WaitingPhrase| phrase.class_kind == class_kind && phrase.key == key;
        if self.urgent.is_some_and(together) || self.waiting.front().is_some_and(is_first) {
            return ClassAnnouncement::AnnouncementPolite;
        }
        class_kind
    }

    /// Notes that the voice took a phrase.
    pub fn note_taken(&mut self, class_kind: ClassAnnouncement, now: Instant, key: Option<u32>) {
        if class_kind == ClassAnnouncement::AnnouncementAssertive {
            self.urgent = Some((now, key));
        }
    }

    /// Keeps one phrase, unless too many wait already. An urgent one takes the first place.
    pub fn keep(
        &mut self,
        phrase: &str,
        class_kind: ClassAnnouncement,
        (key, scope): (Option<u32>, Scope),
        now: Instant,
    ) -> bool {
        let is_urgent = class_kind == ClassAnnouncement::AnnouncementAssertive;
        if self.waiting.len() >= CAPACITY && !(is_urgent && self.make_room()) {
            return false;
        }
        let mut text = NoticeText::new();
        let _ = text.write_str(phrase);
        text.drop_cut_word();
        let waiting = WaitingPhrase {
            text,
            class_kind,
            key,
            scope,
            since: now,
        };
        if is_urgent {
            self.waiting.push_front(waiting);
        } else {
            self.waiting.push_back(waiting);
        }
        true
    }

    // Leave the last one that can be left. What the reader says only once stays.
    fn make_room(&mut self) -> bool {
        let is_repeated = |phrase: &WaitingPhrase| !phrase.scope.outlives_a_key();
        let last = self.waiting.iter().rposition(is_repeated);
        last.and_then(|last| self.waiting.remove(last)).is_some()
    }

    /// Leaves what other pages and applications wanted to say, once the focus is known to be in this
    /// one or in none, and what does not hold any more in the applications, such as a closed window.
    pub fn stay_in(&mut self, place: &UserPlace, now: Instant, holds: impl Fn(Scope) -> bool) {
        self.waiting
            .retain(|phrase| phrase.scope.is_in(place, phrase.since, now) && holds(phrase.scope));
    }

    /// Leaves what waited in the places that are over.
    pub fn leave_if(&mut self, is_over: impl Fn(Scope) -> bool) {
        self.waiting.retain(|phrase| !is_over(phrase.scope));
    }

    /// Tells whether something of the object with the focus waits, so that what comes later goes after it.
    #[must_use]
    pub fn waits_with(&self, object: ObjectId) -> bool {
        self.waiting.iter().any(|phrase| match phrase.scope {
            Scope::Object(focus) | Scope::Echo(focus) | Scope::Written { focus, .. } => {
                focus == object
            }
            _ => false,
        })
    }

    /// Tells how much of the room is taken.
    #[must_use]
    pub fn occupancy(&self) -> Occupancy {
        match self.waiting.len() {
            0 => Occupancy::Empty,
            CAPACITY.. => Occupancy::Full,
            _ => Occupancy::Partial,
        }
    }

    /// Takes the first one that can be said now. What a page says waits until the page is known.
    pub fn take_next(&mut self, key: Option<u32>, web: WebPlace) -> Option<WaitingPhrase> {
        self.waiting.retain(|phrase| phrase.is_current(key));
        let is_held = |phrase: &WaitingPhrase| {
            web == WebPlace::Unknown
                && matches!(phrase.scope, Scope::Page(_) | Scope::Region { .. })
        };
        let index = self.waiting.iter().position(|phrase| !is_held(phrase))?;
        self.waiting.remove(index)
    }

    /// Puts back in the first place what the voice did not take.
    pub fn give_back(&mut self, phrase: WaitingPhrase) {
        self.waiting.push_front(phrase);
    }

    // Tell whether something waits, after forgetting what a later key has silenced.
    fn has_current(&mut self, key: Option<u32>) -> bool {
        self.waiting.retain(|phrase| phrase.is_current(key));
        !self.waiting.is_empty()
    }
}

#[cfg(test)]
#[path = "waiting_speech/test_suite.rs"]
mod test_suite;
