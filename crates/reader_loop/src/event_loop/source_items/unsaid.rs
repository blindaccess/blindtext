//! Gives the voice what applications and the reader itself say, or keeps it until there is room.

use crate::LoopError;
use std::time::Instant;

use domain::{ClassAnnouncement, ObjectAddress, object_current};

use super::super::ReaderLoop;
use application_layer::{
    SpeechRefusal,
    chosen_item::is_in_another_window,
    known_objects::{ancestry::ancestor_check, privacy::may_be_secret},
    live_regions::permissions::is_still_public,
    waiting_speech::{Admission, Occupancy, Scope, UserPlace},
};

impl ReaderLoop {
    /// sends an announcement to the voice with its class and notes it in the journal.
    pub(in crate::event_loop) fn speak_announcement(
        &mut self,
        phrase: &str,
        class_kind: ClassAnnouncement,
    ) -> Result<(), LoopError> {
        self.speak_in(Scope::Anywhere, phrase, class_kind)
            .map(|_| ())
    }

    /// The same for what an object says by itself, which waits only while it is not a password.
    pub(super) fn speak_told(
        &mut self,
        source: &ObjectAddress,
        phrase: &str,
        class_kind: ClassAnnouncement,
    ) -> Result<(), LoopError> {
        let source = source.as_reference();
        let mirror = self.desk.live.service_ref().mirror();
        let object = mirror.id_of(source.sender, source.path);
        let scope = object.map_or(Scope::Anywhere, Scope::Told);
        self.speak_in(scope, phrase, class_kind).map(|_| ())
    }

    /// The same for a text on the screen, which waits only while the user is in its window.
    pub(super) fn speak_shown(
        &mut self,
        source: &ObjectAddress,
        phrase: &str,
        class_kind: ClassAnnouncement,
    ) -> Result<(), LoopError> {
        let source = source.as_reference();
        let mirror = self.desk.live.service_ref().mirror();
        let Some(object) = mirror.id_of(source.sender, source.path) else {
            return Ok(());
        };
        self.speak_in(Scope::Shown(object), phrase, class_kind)
            .map(|_| ())
    }

    // Give an announcement to the voice, or keep it until there is room while the user stays where it
    // makes sense. Tells whether it was not lost.
    pub(in super::super) fn speak_in(
        &mut self,
        scope: Scope,
        phrase: &str,
        class_kind: ClassAnnouncement,
    ) -> Result<bool, LoopError> {
        // the reader is closing, and its last phrase is the one that says so
        if self.commands.exit_request.is_some() {
            return Ok(true);
        }
        let key = self.desk.causes.last_key().map(|key| key.cause);
        let answer_waits = self.announcement.refused.is_some();
        let unsaid = &mut self.announcement.unsaid;
        let Admission {
            class_kind,
            goes_now,
        } = unsaid.admit(class_kind, key, Instant::now(), answer_waits);
        let cause = self.desk.causes.of_source(self.desk.marker.now_ns());
        let taken = goes_now && self.send_announcement(phrase, class_kind, cause)?;
        let unsaid = &mut self.announcement.unsaid;
        if taken {
            unsaid.note_taken(class_kind, Instant::now(), key);
            return Ok(true);
        }
        let is_kept = unsaid.keep(phrase, class_kind, (key, scope), Instant::now());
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
        let key = self.desk.causes.last_key().map(|key| key.cause);
        let unsaid = &mut self.announcement.unsaid;
        let is_kept = unsaid.keep(phrase, class_kind, (key, scope), Instant::now());
        self.counters.rejections_queue += u32::from(!is_kept);
    }

    // Where the user is, for what makes sense only in some places.
    fn user_place(&self) -> UserPlace {
        let focus = self.focus_current();
        UserPlace {
            web: self.page_of_focus(),
            application: Scope::of_application(self.desk.bus.as_str()),
            focus,
            public_focus: focus.filter(|_| self.is_focus_public()),
        }
    }

    /// Give the voice what it had no room for.
    pub(super) fn advance_unsaid(&mut self) -> Result<(), LoopError> {
        // the last answer goes first
        if self.announcement.unsaid.occupancy() == Occupancy::Empty
            || self.announcement.refused.is_some()
        {
            return Ok(());
        }
        let key = self.desk.causes.last_key().map(|key| key.cause);
        let place = self.user_place();
        let left = self.announcement.last_focus.left_window();
        let mirror = self.desk.live.service_ref().mirror();
        let focus = (self.desk.bus.as_str(), self.desk.path.as_str());
        let holds = |scope| match scope {
            Scope::Window(window) => {
                let view = mirror.accessible_object(window);
                left != Some(window) && view.is_some_and(|view| object_current(view.states))
            }
            Scope::Told(source) | Scope::Written { source, .. } => !may_be_secret(mirror, source),
            Scope::Document(document) => place
                .focus
                .is_some_and(|focus| focus == document || ancestor_check(mirror, document, focus)),
            Scope::Shown(source) => mirror.reference(source).is_some_and(|source| {
                source.0 == focus.0 && !is_in_another_window(mirror, focus, source)
            }),
            Scope::Region { page, sources } => {
                sources.are_public(|object| is_still_public(mirror, page, object))
            }
            _ => true,
        };
        let unsaid = &mut self.announcement.unsaid;
        unsaid.stay_in(&place, Instant::now(), holds);
        while let Some(phrase) = self.announcement.unsaid.take_next(key, place.web) {
            if !self.send_announcement(phrase.text.as_str(), phrase.class_kind, 0)? {
                self.announcement.unsaid.give_back(phrase);
                break;
            }
            let unsaid = &mut self.announcement.unsaid;
            unsaid.note_taken(phrase.class_kind, Instant::now(), key);
        }
        Ok(())
    }

    // Leave what the pages of a lost connection wanted to say.
    pub(super) fn discard_unsaid_of_pages(&mut self) {
        let unsaid = &mut self.announcement.unsaid;
        unsaid.leave_if(|scope| scope != Scope::Anywhere && !scope.outlives_a_key());
    }

    // Tell whether the voice took the phrase; only a full queue leaves it for later.
    fn send_announcement(
        &mut self,
        phrase: &str,
        class_kind: ClassAnnouncement,
        cause: u32,
    ) -> Result<bool, LoopError> {
        self.voice.assign_cause(cause);
        match self.voice.announce(phrase, class_kind) {
            Ok(()) => {
                self.journal.note(cause, phrase);
                self.awaited.note_order(Instant::now());
            }
            Err(SpeechRefusal::NoRoom) => return Ok(false),
            Err(SpeechRefusal::Unsayable) => {
                self.counters.declined_items += 1;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(true)
    }
}
