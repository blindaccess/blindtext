//! the loop's text: the focus's first part —new ancestors, name and role— and the retry of the one
//! the engine rejected.

use crate::LoopError;
use std::time::Instant;

use accessible_mirror::{Mirror, navigation_target::ancestors_in};
use domain::{
    ObjectAddress, ObjectId, Role, State, TextFixed, carries_amount_of_children, is_role_window,
    must_announce_ancestor,
};
use messages::language::SessionLanguage;
use messages::speak_focus::{
    CAPACITY_PHRASE_FOCUS, CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS, MAXIMUM_BYTES_ANCESTOR,
    write_ancestor_with_amount, write_focus, write_modal_ancestor,
};

use super::relations::tells_its_row;
use super::{CAPACITY_TEXT, ReaderLoop};
use application_layer::{
    SpeechRefusal,
    known_objects::shell::{is_frame, name_of_focus, panel_in},
    marks::Stage,
    pending_phrase::PendingPart,
    spoken_focus::AncestorChain,
    window_notice::ActivatedWindow,
};

/// What is known of a focus before its first part is written.
#[derive(Clone, Copy)]
pub(super) struct FirstPart<'a> {
    pub window: Option<&'a ActivatedWindow>,
    /// It is another paragraph of the text that already had the focus.
    pub same_text: bool,
}

impl ReaderLoop {
    // Leave what may be a secret by now: the value or the selection of the focus, and its label.
    fn leave_private_retry(&mut self) {
        if self.retry.parts.has(PendingPart::Content) && !self.is_focus_public() {
            self.retry.parts.drop_part(PendingPart::Content);
        }
        let (service, language) = (self.desk.live.service_ref(), self.desk.language);
        if self.retry.parts.has(PendingPart::Related)
            && self.announcement.relations.loses_private(service, language)
        {
            self.retry.parts.drop_part(PendingPart::Related);
        }
    }

    /// retries the text the engine rejected. the voice worker wakes the loop when it processes an
    /// order; this pass takes advantage to request room again, with no short wait and no polling.
    pub(super) fn retry_text(&mut self) -> Result<(), LoopError> {
        self.leave_private_retry();
        let overview = &self.announcement.overview;
        let waiting = self.retry.pending();
        if waiting.is_some_and(|phrase| overview.is_over(phrase.cause())) {
            self.retry.take();
        }
        let Some(pending) = self.retry.pending().filter(|_| self.retry.is_ready()) else {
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
                self.retry.take();
                self.counters.retries_ok += 1;
                if pending.second_item() {
                    self.note_second_taken(pending.cause());
                }
                // only now the user hears of this control, and may come back to the one before
                if self.retry.names_focus() {
                    self.remember_deferred_focus();
                }
                if !pending.annotated() {
                    self.desk
                        .marker
                        .stamp(Stage::OrderTOSpeech, pending.cause());
                    self.journal.note(pending.cause(), self.retry.phrase());
                    self.awaited.await_first(pending.cause());
                }
                self.awaited.note_order(Instant::now());
            }
            // remains pending; the rejection is not counted again
            Err(SpeechRefusal::NoRoom) => {}
            Err(SpeechRefusal::Unsayable) => {
                self.retry.take();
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
        self.desk.phrase.clear();
        let mirror = self.desk.live.service_ref().mirror();
        let Some(accessible_object) = focus_to_announce(
            self.desk.live.service_ref(),
            self.desk.bus.as_str(),
            self.desk.path.as_str(),
        ) else {
            return (false, false);
        };
        let chain = AncestorChain::read(|ids| ancestors_in(mirror, accessible_object.id, ids));
        let ancestors = &mut self.announcement.last_focus.ancestors;
        // the window that was said by its title, once it is known where it is
        if let Some(window) = self.announcement.titled.as_ref()
            && let window = window.as_reference()
            && let Some(window) = mirror.id_of(window.sender, window.path)
            && ancestors.know_title(&chain, window)
        {
            self.announcement.titled = None;
        }
        let ids = chain.as_slice();
        let panel = panel_in(mirror, ids, self.desk.bus.as_str());
        let presentation = AncestorPresentation::of(panel, self.announcement.overview.announced());
        let language = self.desk.language;
        let is_window = is_role_window(accessible_object.role);
        if !is_window
            && let Some(said) =
                write_window_title(&mut self.desk.phrase, focus.window, ids, mirror, language)
        {
            self.announcement.titled = Some(said);
        }
        let ancestors = &mut self.announcement.last_focus.ancestors;
        let new_entries = ancestors.new_in(&chain);
        write_ancestors(
            &mut self.desk.phrase,
            new_entries,
            mirror,
            presentation,
            language,
        );
        ancestors.enter(chain, is_window);
        let name = name_of_focus(panel, &accessible_object, language);
        let service = self.desk.live.service_ref();
        let by_row = tells_its_row(service, self.desk.bus.as_str(), &accessible_object);
        let object = (&accessible_object, focus.same_text, by_row);
        write_name_and_role(&mut self.desk.phrase, name, object, language)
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
    service: &'a crate::applications::AppQueries,
    bus: &str,
    path: &str,
) -> Option<domain::AccessibleObject<'a>> {
    let mirror = service.mirror();
    let id = mirror.id_of(bus, path)?;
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
    window: Option<&ActivatedWindow>,
    ancestors: &[ObjectId],
    mirror: &Mirror,
    language: SessionLanguage,
) -> Option<ObjectAddress> {
    let window = window.filter(|_| {
        !ancestors.iter().any(|id| {
            mirror
                .accessible_object(*id)
                .is_some_and(|ancestor| is_role_window(ancestor.role))
        })
    })?;
    let title = Some(window.title());
    let _ = messages::speak_focus::write_ancestor_focus(phrase, title, Role::Pane, language);
    Some(*window.address())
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

// GNOME's overview is said with its name in the language of the reader, without the role.
fn write_overview(phrase: &mut TextFixed<CAPACITY_TEXT>, name: &str, language: SessionLanguage) {
    use std::fmt::Write as _;
    let name = messages::environment::overview(name, language);
    let separator = messages::speak_focus::SEPARATOR_ANCESTOR;
    let _ = write!(phrase, "{name}{separator}");
}

/// writes the new ancestors that the domain rule says to announce, each with its name and role, and
/// with the child count when the role carries it and `include_child_count` asks for it (the new focus, not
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
        if presentation.overview.is_some() && is_frame(&ancestor) {
            continue;
        }
        let named = ancestor.object_name.is_some_and(|label| !label.is_empty());
        if !must_announce_ancestor(ancestor.role, named) {
            continue;
        }
        if phrase.len().saturating_add(MAXIMUM_BYTES_ANCESTOR) > upper_bound {
            break;
        }
        if presentation.overview == Some(id)
            && let Some(name) = ancestor.object_name
        {
            if presentation.announced_overview != Some(id) {
                write_overview(phrase, name, language);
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
