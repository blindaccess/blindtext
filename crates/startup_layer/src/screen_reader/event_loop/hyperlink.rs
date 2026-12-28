use std::error::Error;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

use domain::{MAXIMUM_ANCESTORS, ObjectId, TextFixed, object_current};
use infrastructure_atspi::input_event::{AtspiEvent, ReferenceObject};
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::mirror::arena::MAXIMUM_TEXT;
use infrastructure_atspi::service::{ErrorService, IndexLink, RequestLink, StateLink};
use messages::screen_reader::write_link_selected;

use super::ReaderLoop;
use super::relations::Destination;

/// The wait for a question that does not fit among those in flight.
const PAUSE_WITHOUT_ROOM: Duration = Duration::from_millis(20);
/// Times that an application without an answer is asked again. After them the link has no name.
const MAXIMUM_LATE: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Disambiguation {
    navigation_target: ObjectId,
    hypertext: ObjectId,
    item_index: IndexLink,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Notice {
    InProgress(Disambiguation),
    Resolved(Disambiguation),
    /// The question had no room, and it is asked again at this time.
    Waiting(Disambiguation, Instant),
}

impl Notice {
    fn selection(self) -> Disambiguation {
        match self {
            Self::InProgress(selection)
            | Self::Resolved(selection)
            | Self::Waiting(selection, _) => selection,
        }
    }

    // What to do after a question. The one of before is already lost, so one without room waits.
    fn after_question(
        selection: Disambiguation,
        refusal: Option<&ErrorService>,
        now: Instant,
    ) -> Option<Self> {
        match refusal {
            None => Some(Self::InProgress(selection)),
            Some(refusal) => refusal
                .lacks_room()
                .then_some(Self::Waiting(selection, now + PAUSE_WITHOUT_ROOM)),
        }
    }
}

pub(super) struct SelectionOfLink {
    request: RequestLink,
    notice: Option<Notice>,
    object_name: TextFixed<MAXIMUM_TEXT>,
    /// Times that the application did not answer in time about the same notice.
    late: u8,
    /// What was said last, with the mark of the link that was there.
    declared_value: Option<(Disambiguation, u64)>,
}

impl SelectionOfLink {
    pub(super) fn new_instance() -> Self {
        Self {
            request: RequestLink::new_item(),
            notice: None,
            object_name: TextFixed::new_item(),
            late: 0,
            declared_value: None,
        }
    }

    // Go on after a question of the way to the link that did not bring it. No other event would.
    fn after_failure(&mut self, selection: Disambiguation, refusal: Option<&ErrorService>) {
        let now = Instant::now();
        self.object_name.clear();
        self.notice = match refusal {
            Some(refusal) => Notice::after_question(selection, Some(refusal), now),
            None if self.request.is_final() => None,
            None if self.late < MAXIMUM_LATE => {
                self.late += 1;
                Some(Notice::Waiting(selection, now))
            }
            None => Some(Notice::Resolved(selection)),
        };
    }

    // When the reader has to wake up to ask again.
    pub(super) const fn deadline(&self) -> Option<Instant> {
        match self.notice {
            Some(Notice::Waiting(_, when)) => Some(when),
            _ => None,
        }
    }

    // The mark of the link that answered: the page may put another one in the same place.
    fn mark(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        let link = (self.request.path_anchor(), self.object_name.as_str());
        link.hash(&mut hasher);
        hasher.finish()
    }
}

fn contains_the_focus(mirror: &Mirror, hypertext: ObjectId, navigation_target: ObjectId) -> bool {
    std::iter::successors(Some(navigation_target), |id| {
        mirror.accessible_object(*id)?.as_domain().parent_node
    })
    .take(MAXIMUM_ANCESTORS)
    .any(|id| id == hypertext)
        && mirror
            .accessible_object(hypertext)
            .is_some_and(|view| !view.defunct() && object_current(view.states))
}

fn selection_in_focus(
    mirror: &Mirror,
    navigation_target: ObjectId,
    input_event: &AtspiEvent<'_>,
) -> Option<Disambiguation> {
    let item_index = IndexLink::new_item(input_event.data1)?;
    let hypertext = mirror.id_de(
        input_event.accessible_object.sender,
        input_event.accessible_object.file_path,
    )?;
    contains_the_focus(mirror, hypertext, navigation_target).then_some(Disambiguation {
        navigation_target,
        hypertext,
        item_index,
    })
}

impl ReaderLoop {
    pub(super) fn handle_links_of_the_batch(&mut self, focus_from: Option<Instant>) {
        if focus_from.is_some() {
            self.revalidate_last_link();
        }
        let mut events = self
            .verification_batch
            .displayable_with_time()
            .filter(|(input_event, _, hour)| {
                input_event.class_kind == "Object"
                    && input_event.value_type == "LinkSelected"
                    && input_event.accessible_object.sender == self.bus.as_str()
                    && focus_from.is_none_or(|desde| *hour >= desde)
            })
            .peekable();
        if events.peek().is_none() {
            return;
        }
        let Some(navigation_target) = self.focus_current() else {
            return;
        };
        let mirror = self.live.service_ref().mirror();
        let Some(selection) = events
            .filter_map(|(input_event, _, _)| {
                selection_in_focus(mirror, navigation_target, &input_event)
            })
            .last()
        else {
            return;
        };

        // The same place may have another link by now, so what waits for the voice is asked again.
        self.announcement.hyperlink.late = 0;
        self.ask_link(selection);
    }

    // Ask what link is in this place now, or later if there is no room.
    fn ask_link(&mut self, selection: Disambiguation) {
        let service = self.live.service();
        let hypertext = service.mirror().reference(selection.hypertext);
        let hypertext = hypertext.and_then(|(sender, file_path)| {
            Destination::desde(ReferenceObject { sender, file_path })
        });
        let hyperlink = &mut self.announcement.hyperlink;
        hyperlink.notice = hypertext.and_then(|hypertext| {
            let sent = service.start_link(
                &mut hyperlink.request,
                hypertext.reference(),
                selection.item_index,
            );
            Notice::after_question(selection, sent.as_ref().err(), Instant::now())
        });
    }

    fn revalidate_last_link(&mut self) {
        if let Some((last_entry, _)) = self.announcement.hyperlink.declared_value
            && self.focus_current() != Some(last_entry.navigation_target)
        {
            self.discard_link();
        }
    }

    pub(super) fn advance_link(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(selection) = self.announcement.hyperlink.notice.map(Notice::selection) else {
            return Ok(());
        };
        let mirror = self.live.service_ref().mirror();
        if self.focus_current() != Some(selection.navigation_target)
            || !contains_the_focus(mirror, selection.hypertext, selection.navigation_target)
        {
            self.discard_link();
            return Ok(());
        }
        if let Some(when) = self.announcement.hyperlink.deadline() {
            if when <= Instant::now() {
                self.ask_link(selection);
            }
            return Ok(());
        }
        if !self.resolve_link(selection) {
            return Ok(());
        }
        self.enqueue_link(selection)
    }

    // Tell whether nothing private would be said. A link that never answered has no name to say.
    fn can_say_link(&self) -> bool {
        let link = &self.announcement.hyperlink;
        link.object_name.is_empty() || self.live.service_ref().is_link_public(&link.request)
    }

    fn enqueue_link(&mut self, selection: Disambiguation) -> Result<(), Box<dyn Error>> {
        if self.batch.is_some() || self.voice.active() || self.retry.pending().is_some() {
            return Ok(());
        }
        let hyperlink = &self.announcement.hyperlink;
        let mark = hyperlink.mark();
        let is_said = hyperlink.declared_value == Some((selection, mark));
        if is_said || hyperlink.request.path_anchor() == self.file_path.as_str() {
            self.announcement.hyperlink.notice = None;
            return Ok(());
        }
        if !self.can_say_link() {
            // it became private while the voice was busy
            self.announcement.hyperlink.notice = None;
            return Ok(());
        }
        self.phrase.clear();
        write_link_selected(
            &mut self.phrase,
            hyperlink.object_name.as_str(),
            self.voice.language(),
        )?;
        if self.enqueue_change_focus()? {
            self.announcement.hyperlink.notice = None;
            self.announcement.hyperlink.declared_value = Some((selection, mark));
        }
        Ok(())
    }

    fn resolve_link(&mut self, selection: Disambiguation) -> bool {
        let hyperlink = &mut self.announcement.hyperlink;
        match hyperlink.notice {
            Some(Notice::Resolved(_)) => true,
            None | Some(Notice::Waiting(..)) => false,
            Some(Notice::InProgress(_)) => {
                let service = self.live.service();
                match service.advance_link(&mut hyperlink.request, &mut hyperlink.object_name) {
                    Ok(StateLink::Completed) => {
                        hyperlink.notice = Some(Notice::Resolved(selection));
                        true
                    }
                    Ok(StateLink::InProgress) => false,
                    outcome => {
                        service.cancel_link(&mut hyperlink.request);
                        hyperlink.after_failure(selection, outcome.as_ref().err());
                        matches!(hyperlink.notice, Some(Notice::Resolved(_)))
                    }
                }
            }
        }
    }

    pub(super) fn discard_link(&mut self) {
        let hyperlink = &mut self.announcement.hyperlink;
        self.live.service().cancel_link(&mut hyperlink.request);
        hyperlink.notice = None;
        hyperlink.declared_value = None;
    }
}

#[cfg(test)]
mod test_suite {
    use infrastructure_atspi::session::ErrorSession;
    use infrastructure_dbus::EndRequest;

    use super::*;

    // The second notice of a link cancels the question of the first one, so it cannot be lost too.
    #[test]
    fn a_link_without_room_is_asked_again() {
        let object = ObjectId::new_item(1).unwrap();
        let selection = Disambiguation {
            navigation_target: object,
            hypertext: object,
            item_index: IndexLink::new_item(2).unwrap(),
        };
        let now = Instant::now();
        let room = ErrorService::Session(ErrorSession::WithoutResponse(EndRequest::Denied));
        let mut link = SelectionOfLink::new_instance();
        link.notice = Notice::after_question(selection, Some(&room), now);
        assert_eq!(link.deadline(), Some(now + PAUSE_WITHOUT_ROOM));
        assert_eq!(link.notice.map(Notice::selection), Some(selection));
        link.notice = Notice::after_question(selection, None, now);
        assert_eq!(link.notice, Some(Notice::InProgress(selection)));
        assert_eq!(link.deadline(), None);
        // an answer that does not come is asked again, and in the end the link is said without it
        for late in 1..=MAXIMUM_LATE {
            link.after_failure(selection, None);
            assert!(link.deadline().is_some());
            assert_eq!(link.late, late);
        }
        link.after_failure(selection, None);
        assert_eq!(link.notice, Some(Notice::Resolved(selection)));
        link.after_failure(selection, Some(&room));
        assert!(link.deadline().is_some());
        let gone = ErrorService::Omitted;
        assert_eq!(Notice::after_question(selection, Some(&gone), now), None);
    }
}
