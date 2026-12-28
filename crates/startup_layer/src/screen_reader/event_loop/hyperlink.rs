use std::error::Error;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Instant;

use domain::{MAXIMUM_ANCESTORS, ObjectId, TextFixed, object_current};
use infrastructure_atspi::input_event::{AtspiEvent, ReferenceObject};
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::mirror::arena::MAXIMUM_TEXT;
use infrastructure_atspi::service::{IndexLink, RequestLink, StateLink};
use messages::screen_reader::write_link_selected;

use super::ReaderLoop;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Disambiguation {
    navigation_target: ObjectId,
    hypertext: ObjectId,
    item_index: IndexLink,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Notice {
    InProgress(Disambiguation),
    Resolved(Disambiguation),
}

impl Notice {
    fn selection(self) -> Disambiguation {
        match self {
            Self::InProgress(selection) | Self::Resolved(selection) => selection,
        }
    }
}

pub(super) struct SelectionOfLink {
    request: RequestLink,
    notice: Option<Notice>,
    object_name: TextFixed<MAXIMUM_TEXT>,
    /// What was said last, with the mark of the link that was there.
    declared_value: Option<(Disambiguation, u64)>,
}

impl SelectionOfLink {
    pub(super) fn new_instance() -> Self {
        Self {
            request: RequestLink::new_item(),
            notice: None,
            object_name: TextFixed::new_item(),
            declared_value: None,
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

fn selection_in_focus<'a>(
    mirror: &Mirror,
    navigation_target: ObjectId,
    input_event: &AtspiEvent<'a>,
) -> Option<(ReferenceObject<'a>, Disambiguation)> {
    let item_index = IndexLink::new_item(input_event.data1)?;
    let hypertext = mirror.id_de(
        input_event.accessible_object.sender,
        input_event.accessible_object.file_path,
    )?;
    contains_the_focus(mirror, hypertext, navigation_target).then_some((
        input_event.accessible_object,
        Disambiguation {
            navigation_target,
            hypertext,
            item_index,
        },
    ))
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
        let Some((reference, selection)) = events
            .filter_map(|(input_event, _, _)| {
                selection_in_focus(mirror, navigation_target, &input_event)
            })
            .last()
        else {
            return;
        };

        // The same place may have another link by now, so what waits for the voice is asked again.
        let hyperlink = &mut self.announcement.hyperlink;
        let service = self.live.service();
        hyperlink.notice = service
            .start_link(&mut hyperlink.request, reference, selection.item_index)
            .ok()
            .map(|()| Notice::InProgress(selection));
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
        if !self.resolve_link(selection) {
            return Ok(());
        }
        self.enqueue_link(selection)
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
            None => false,
            Some(Notice::InProgress(_)) => {
                let service = self.live.service();
                match service.advance_link(&mut hyperlink.request, &mut hyperlink.object_name) {
                    Ok(StateLink::Completed) => {
                        hyperlink.notice = Some(Notice::Resolved(selection));
                        true
                    }
                    Ok(StateLink::InProgress) => false,
                    Ok(StateLink::Unsuccessful) | Err(_) => {
                        service.cancel_link(&mut hyperlink.request);
                        hyperlink.notice = None;
                        false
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
