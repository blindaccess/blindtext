//! Asks for the link that an application marks inside the focus, and says its name.

use crate::LoopError;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Instant;

use crate::applications::RequestLink;
use accessible_mirror::MAXIMUM_TEXT;
use application_layer::{
    chosen_link::{ChosenLink, LinkPlace, LinkTurn, contains_focus, marked_link},
    queries::{AskedLink, EventBatch, LinkQueries, Reply},
};
use domain::{Happening, ObjectAddress, ObjectProperty, ReferenceObject, TextFixed};
use messages::screen_reader::write_link_selected;

use super::ReaderLoop;

/// The question about the marked link, with the name that it brings.
pub(super) struct SelectionOfLink {
    request: RequestLink,
    chosen: ChosenLink,
    object_name: TextFixed<MAXIMUM_TEXT>,
}

impl SelectionOfLink {
    // Reserve the question once.
    pub(super) fn new() -> Self {
        Self {
            request: RequestLink::default(),
            chosen: ChosenLink::default(),
            object_name: TextFixed::new(),
        }
    }

    // When the reader has to wake up to ask again.
    pub(super) const fn deadline(&self) -> Option<Instant> {
        self.chosen.deadline()
    }

    // The mark of the link that answered: the page may put another one in the same place.
    fn mark(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        let link = (self.request.path_anchor(), self.object_name.as_str());
        link.hash(&mut hasher);
        hasher.finish()
    }
}

impl ReaderLoop {
    pub(super) fn handle_links_of_the_batch(&mut self, focus_from: Option<Instant>) {
        if focus_from.is_some() {
            self.revalidate_last_link();
        }
        let mut events = self
            .events
            .told()
            .filter(|(event, hour)| {
                matches!(event.what, Happening::Link(_))
                    && event.source.sender == self.desk.bus.as_str()
                    && focus_from.is_none_or(|from| *hour >= from)
            })
            .peekable();
        if events.peek().is_none() {
            drop(events);
            self.renew_link_name();
            return;
        }
        let Some(focus) = self.focus_current() else {
            return;
        };
        let mirror = self.desk.live.service_ref().mirror();
        let Some(selection) = events
            .filter_map(|(event, _)| marked_link(mirror, focus, &event))
            .last()
        else {
            return;
        };

        // The same place may have another link by now, so what waits for the voice is asked again.
        self.announcement.hyperlink.chosen.note_event();
        self.ask_link(selection);
    }

    // Ask again for the link that waits for the voice if its name has changed.
    fn renew_link_name(&mut self) {
        let hyperlink = &self.announcement.hyperlink;
        let Some(selection) = hyperlink.chosen.place() else {
            return;
        };
        let anchor = ReferenceObject {
            sender: self.desk.bus.as_str(),
            path: hyperlink.request.path_anchor(),
        };
        let is_renamed = self.events.told().any(|(event, _)| {
            event.property() == Some(ObjectProperty::Name) && event.source == anchor
        });
        if is_renamed {
            self.announcement.hyperlink.chosen.note_event();
            self.ask_link(selection);
        }
    }

    // Ask what link is in this place now, or later if there is no room.
    fn ask_link(&mut self, selection: LinkPlace) {
        let service = self.desk.live.service();
        let hypertext = service.mirror().reference(selection.hypertext);
        let hypertext = hypertext.and_then(|(sender, path)| {
            ObjectAddress::from_reference(ReferenceObject { sender, path })
        });
        let hyperlink = &mut self.announcement.hyperlink;
        let Some(hypertext) = hypertext else {
            hyperlink.chosen.finish(None);
            return;
        };
        let sent = service.start_link(
            &mut hyperlink.request,
            hypertext.as_reference(),
            selection.index,
        );
        let chosen = &mut hyperlink.chosen;
        chosen.note_question(selection, sent.as_ref().err(), Instant::now());
    }

    // The focus is another one, so the link that was said may be said again.
    fn revalidate_last_link(&mut self) {
        let focus = self.focus_current();
        if self.announcement.hyperlink.chosen.is_of_another(focus) {
            self.discard_link();
        }
    }

    // Ask, collect or say the marked link, while its text is around the focus.
    pub(super) fn advance_link(&mut self) -> Result<(), LoopError> {
        let Some(selection) = self.announcement.hyperlink.chosen.place() else {
            return Ok(());
        };
        let mirror = self.desk.live.service_ref().mirror();
        if self.focus_current() != Some(selection.focus)
            || !contains_focus(mirror, selection.hypertext, selection.focus)
        {
            self.discard_link();
            return Ok(());
        }
        match self.link_turn() {
            LinkTurn::Ask(selection) => {
                self.ask_link(selection);
                return Ok(());
            }
            LinkTurn::Collect(selection) => self.collect_link(selection),
            LinkTurn::Nothing | LinkTurn::Say(_) => {}
        }
        if self.link_turn() == LinkTurn::Say(selection) {
            return self.enqueue_link(selection);
        }
        Ok(())
    }

    // What to do now about the marked link.
    fn link_turn(&self) -> LinkTurn {
        self.announcement.hyperlink.chosen.turn(Instant::now())
    }

    // Tell whether nothing private would be said. A link that never answered has no name to say.
    fn can_say_link(&self) -> bool {
        let link = &self.announcement.hyperlink;
        link.object_name.is_empty() || self.desk.live.service_ref().is_link_public(&link.request)
    }

    fn enqueue_link(&mut self, selection: LinkPlace) -> Result<(), LoopError> {
        if self.details.pending.is_some() || self.voice.active() || self.retry.pending().is_some() {
            return Ok(());
        }
        let hyperlink = &self.announcement.hyperlink;
        let mark = hyperlink.mark();
        let is_said = hyperlink.chosen.was_said(selection, mark);
        if is_said || hyperlink.request.path_anchor() == self.desk.path.as_str() {
            self.announcement.hyperlink.chosen.finish(None);
            return Ok(());
        }
        if !self.can_say_link() {
            // it became private while the voice was busy
            self.announcement.hyperlink.chosen.finish(None);
            return Ok(());
        }
        self.desk.phrase.clear();
        write_link_selected(
            &mut self.desk.phrase,
            (
                hyperlink.object_name.as_str(),
                hyperlink.object_name.trimmed(),
            ),
            self.desk.language,
        )?;
        if self.enqueue_change_focus()? {
            let said = Some((selection, mark));
            self.announcement.hyperlink.chosen.finish(said);
        }
        Ok(())
    }

    // Read the name of the link, if it came.
    fn collect_link(&mut self, selection: LinkPlace) {
        let hyperlink = &mut self.announcement.hyperlink;
        let service = self.desk.live.service();
        match service.advance_link(&mut hyperlink.request, &mut hyperlink.object_name) {
            Ok(Reply::Ready(())) => hyperlink.chosen.note_answer(selection),
            Ok(Reply::Pending) => {}
            outcome => {
                service.cancel_link(&mut hyperlink.request);
                hyperlink.object_name.clear();
                let failure = (outcome.as_ref().err(), hyperlink.request.is_final());
                hyperlink
                    .chosen
                    .note_failure(selection, failure, Instant::now());
            }
        }
    }

    pub(super) fn discard_link(&mut self) {
        let hyperlink = &mut self.announcement.hyperlink;
        self.desk.live.service().cancel_link(&mut hyperlink.request);
        hyperlink.chosen = ChosenLink::default();
    }
}
