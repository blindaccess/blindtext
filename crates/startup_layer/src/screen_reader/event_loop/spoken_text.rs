//! the loop's text: the focus's first part —new ancestors, name and role— and the retry of the one
//! the engine rejected.

use std::error::Error;
use std::time::Instant;

use domain::{
    ObjectId, Role, State, TextFixed, ancestors_new, carries_amount_of_children, is_role_window,
    must_announce_ancestor,
};
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::navigation_target::ancestors_in;
use infrastructure_speech::ErrorEngineSpeech;
use messages::language::SessionLanguage;
use messages::speak_focus::{
    CAPACITY_PHRASE_FOCUS, CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS, MAXIMUM_BYTES_ANCESTOR,
    write_ancestor_with_amount, write_focus, write_modal_ancestor,
};

use super::pane::PendingWindow;
use super::relations::{Destination, tells_its_row};
use super::{CAPACITY_TEXT, MAXIMUM_ANCESTORS, ReaderLoop};
use crate::screen_reader::stages::Stage;

/// What is known of a focus before its first part is written.
#[derive(Clone, Copy)]
pub(super) struct FirstPart<'a> {
    pub window: Option<&'a PendingWindow>,
    /// It is another paragraph of the text that already had the focus.
    pub same_text: bool,
}

impl ReaderLoop {
    /// retries the text the engine rejected. the voice worker wakes the loop when it processes an
    /// order; this pass takes advantage to request room again, with no short wait and no polling.
    pub(super) fn retry_text(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(pending) = self.retry.pending() else {
            return Ok(());
        };
        self.voice.assign_cause(pending.cause());
        let outcome = if pending.second_item() {
            self.voice.keep_going(self.retry.phrase())
        } else {
            self.voice.say(self.retry.phrase())
        };
        match outcome {
            Ok(()) => {
                self.retry.approve();
                self.counters.retries_ok += 1;
                if pending.second_item() {
                    self.counters.seconds_sayings += 1;
                }
                if !pending.annotated() {
                    self.indicator.stamp(Stage::OrderTOSpeech, pending.cause());
                    self.journal.note(pending.cause(), self.retry.phrase());
                    self.waiting_pcm = Some(pending.cause());
                }
                self.last_order = Instant::now();
            }
            // remains pending; the rejection is not counted again
            Err(ErrorEngineSpeech::QueueFull) => {}
            Err(ErrorEngineSpeech::TextLong | ErrorEngineSpeech::TextWithNul) => {
                self.retry.approve();
                self.counters.declined_items += 1;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }

    /// arms the first part with what the mirror already knows: the new ancestors since the last
    /// focus, fresh name and role, without querying the bus. returns whether the text says the
    /// object's name and whether it says its role.
    ///
    /// if the object is not yet in the mirror, nothing is waited for: nothing is said, and the
    /// batch fills the mirror for the next focus (f11.009).
    ///
    /// A paragraph of the same text is told by its text, so then only its ancestors are written.
    pub(super) fn write_first_part(&mut self, focus: FirstPart<'_>) -> (bool, bool) {
        self.phrase.clear();
        let mirror = self.live.service_ref().mirror();
        let Some(accessible_object) = focus_to_announce(
            self.live.service_ref(),
            self.bus.as_str(),
            self.file_path.as_str(),
        ) else {
            return (false, false);
        };
        let length = ancestors_in(mirror, accessible_object.id, &mut self.ancestors_current);
        if let Some(context) = self.context_of_the_title(length) {
            (self.ancestors_previous, self.ancestors_previous_long) = context;
            self.announcement.titled = None;
        }
        let new_entries = ancestors_new(
            &self.ancestors_previous[..self.ancestors_previous_long],
            &self.ancestors_current[..length],
        );
        let panel =
            super::overview::panel_en(mirror, &self.ancestors_current[..length], self.bus.as_str());
        let presentation = AncestorPresentation::of(panel, self.announcement.overview.announced());
        let language = self.voice.language();
        if !is_role_window(accessible_object.role)
            && let chain = &self.ancestors_current[..length]
            && let Some(said) =
                write_window_title(&mut self.phrase, focus.window, chain, mirror, language)
        {
            self.announcement.titled = Some(said);
        }
        let phrase = &mut self.phrase;
        write_ancestors(phrase, new_entries, mirror, presentation, language);
        // A compositor frame must not replace the last control's context.
        if !is_role_window(accessible_object.role) {
            self.ancestors_previous = self.ancestors_current;
            self.ancestors_previous_long = length;
        }
        self.ancestors_current_long = length;
        let name = super::overview::name_of_focus(panel, &accessible_object, language);
        let service = self.live.service_ref();
        let by_row = tells_its_row(service, self.bus.as_str(), &accessible_object);
        let object = (&accessible_object, focus.same_text, by_row);
        write_name_and_role(&mut self.phrase, name, object, language)
    }

    // The ancestors that were said when only the title of their window was known.
    fn context_of_the_title(
        &self,
        length: usize,
    ) -> Option<([ObjectId; MAXIMUM_ANCESTORS], usize)> {
        let window = self.announcement.titled.as_ref()?.reference();
        let mirror = self.live.service_ref().mirror();
        let window = mirror.id_de(window.sender, window.file_path)?;
        let chain = &self.ancestors_current[..length];
        let inside = chain.iter().position(|ancestor| *ancestor == window)? + 1;
        let previous = &self.ancestors_previous[..self.ancestors_previous_long];
        let said = |ancestor: &&ObjectId| previous.contains(ancestor);
        let length = inside + chain[inside..].iter().take_while(said).count();
        Some((self.ancestors_current, length))
    }
}

// Write the name and role, or hold both until the content of the row arrives.
fn write_name_and_role(
    phrase: &mut TextFixed<CAPACITY_TEXT>,
    name: Option<&str>,
    (object, same_text, by_row): (&domain::AccessibleObject<'_>, bool, bool),
    language: SessionLanguage,
) -> (bool, bool) {
    // the text of the paragraph comes instead
    if same_text && object.role == Role::Paragraph {
        return (true, true);
    }
    if by_row {
        return (false, false);
    }
    let _ = write_focus(phrase, name, object.role, language);
    (name.is_some(), object.role != Role::Invalid)
}

// Skip transient controls and internal shell objects.
fn focus_to_announce<'a>(
    service: &'a infrastructure_atspi::service::ServiceMirror,
    bus: &str,
    file_path: &str,
) -> Option<domain::AccessibleObject<'a>> {
    let mirror = service.mirror();
    let id = mirror.id_de(bus, file_path)?;
    let object = mirror.accessible_object(id)?.as_domain();
    if object.states.includes(State::Transient)
        || super::overview::is_focus_placeholder(service, bus, &object)
    {
        return None;
    }
    Some(object)
}

// Chromium can expose a focused entry before its frame. Gives the window if its title was written.
pub(super) fn write_window_title(
    phrase: &mut TextFixed<CAPACITY_TEXT>,
    window: Option<&PendingWindow>,
    ancestors: &[ObjectId],
    mirror: &Mirror,
    language: SessionLanguage,
) -> Option<Destination> {
    let window = window.filter(|_| {
        !ancestors.iter().any(|id| {
            mirror
                .accessible_object(*id)
                .is_some_and(|ancestor| is_role_window(ancestor.role))
        })
    })?;
    let title = Some(window.title());
    let _ = messages::speak_focus::write_ancestor_focus(phrase, title, Role::Pane, language);
    window.reference()
}

/// Options for presenting an ancestor chain.
#[derive(Clone, Copy)]
pub(super) struct AncestorPresentation {
    pub overview: Option<ObjectId>,
    pub announced_overview: Option<ObjectId>,
    pub include_child_count: bool,
}

impl AncestorPresentation {
    // The way to a new focus tells how many children each container has.
    const fn of(overview: Option<ObjectId>, announced_overview: Option<ObjectId>) -> Self {
        Self {
            overview,
            announced_overview,
            include_child_count: true,
        }
    }
}

/// writes the new ancestors that the domain rule says to announce, each with its name and role, and
/// with the child count when the role carries it and `con_cantidad` asks for it (the new focus, not
/// «where am I», which already states the position). it always leaves room for the object's phrase:
/// if one more ancestor does not fit, it skips it. since the chain goes from root to parent, what
/// is lost is what is closest to the object, never the window.
pub(super) fn write_ancestors(
    phrase: &mut TextFixed<CAPACITY_TEXT>,
    new_entries: &[ObjectId],
    mirror: &Mirror,
    presentation: AncestorPresentation,
    language: SessionLanguage,
) {
    let upper_bound = CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS - CAPACITY_PHRASE_FOCUS;
    for &id in new_entries {
        let Some(view) = mirror.accessible_object(id) else {
            continue;
        };
        let ancestor = view.as_domain();
        if presentation.overview.is_some() && super::overview::is_frame(&ancestor) {
            continue;
        }
        let named = ancestor
            .object_name
            .is_some_and(|spoken_text| !spoken_text.is_empty());
        if !must_announce_ancestor(ancestor.role, named) {
            continue;
        }
        if phrase.len().saturating_add(MAXIMUM_BYTES_ANCESTOR) > upper_bound {
            break;
        }
        // GNOME's overview is said with its Spanish name, without the role: «Vista general.»
        if let Some(object_name) = ancestor
            .object_name
            .filter(|_| presentation.overview == Some(id))
        {
            if presentation.announced_overview != Some(id) {
                use std::fmt::Write as _;
                let object_name = messages::environment::overview(object_name, language);
                let _ = write!(
                    phrase,
                    "{object_name}{}",
                    messages::speak_focus::SEPARATOR_ANCESTOR
                );
            }
            continue;
        }
        if ancestor.states.includes(State::Modal) {
            let _ = write_modal_ancestor(phrase, ancestor.object_name, ancestor.role, language);
        } else {
            let quantity = view.amount_children.filter(|_| {
                presentation.include_child_count && carries_amount_of_children(ancestor.role)
            });
            let _ = write_ancestor_with_amount(
                phrase,
                ancestor.object_name,
                ancestor.role,
                quantity,
                language,
            );
        }
    }
}
