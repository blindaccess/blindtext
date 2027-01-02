//! A container with focus can direct the reading focus to its active descendant.

use std::fmt::Write as _;
use std::time::Instant;

use crate::applications::AppQueries;
use crate::applications::Batch;
use accessible_mirror::{Mirror, PATH_NULL, ViewObject, option_flags};
use domain::{AccessibleEvent, Happening, ObjectId, ReferenceObject, Role, State, object_current};

use super::ReaderLoop;
use super::displaced_focus::focused_object;
use application_layer::{
    chosen_item::is_in_another_window,
    known_objects::ancestry::ancestor_check,
    queries::{EventBatch, LabelApplication},
    switcher_choice::switcher_choice,
};

#[derive(Default)]
pub(super) struct DescendantActive {
    origin_state: Option<ObjectId>,
}

impl DescendantActive {
    pub(super) const fn origin_state(&self) -> Option<ObjectId> {
        self.origin_state
    }

    // Track focused controls and native menus in event order.
    fn choose<'a>(
        &mut self,
        event: &AccessibleEvent<'a>,
        service: &AppQueries,
        focus: ReferenceObject<'_>,
        allows_descendant: &mut bool,
    ) -> Option<ReferenceObject<'a>> {
        let mirror = service.mirror();
        match event.what {
            Happening::State { state, is_on } => {
                if accepts_focus(service, focus, (event, state, is_on), *allows_descendant) {
                    self.origin_state = None;
                    *allows_descendant = true;
                    return Some(event.source);
                }
                if event.turns(State::Focused, false)
                    && self.origin_state.is_some()
                    && self.origin_state == mirror.id_of(event.source.sender, event.source.path)
                {
                    self.origin_state = None;
                }
                None
            }
            Happening::ActiveDescendant(_) if *allows_descendant => {
                self.choose_descendant(event, mirror, focus)
            }
            _ => None,
        }
    }

    fn choose_descendant<'a>(
        &mut self,
        event: &AccessibleEvent<'a>,
        mirror: &Mirror,
        focus: ReferenceObject<'_>,
    ) -> Option<ReferenceObject<'a>> {
        let destination = destination_of_event(event)?;
        let origin_state = mirror.id_of(event.source.sender, event.source.path)?;
        if !self.allows(mirror, origin_state, focus) {
            return None;
        }
        match destination {
            DestinationDescendant::Object(accessible_object) => {
                // the container may tell it when it is already in another window
                let container = event.source;
                if is_in_another_window(
                    mirror,
                    (container.sender, container.path),
                    (accessible_object.sender, accessible_object.path),
                ) {
                    return None;
                }
                self.origin_state = Some(origin_state);
                Some(accessible_object)
            }
            DestinationDescendant::Blank => {
                self.origin_state = None;
                Some(event.source)
            }
        }
    }

    fn allows(&self, mirror: &Mirror, origin_state: ObjectId, focus: ReferenceObject<'_>) -> bool {
        let Some(container) = mirror.accessible_object(origin_state) else {
            return false;
        };
        if !object_current(container.states) {
            return false;
        }
        if self.origin_state == Some(origin_state) {
            return true;
        }
        let Some(navigation_target) = mirror
            .id_of(focus.sender, focus.path)
            .and_then(|id| mirror.accessible_object(id))
        else {
            return false;
        };
        // GTK3 removes focus from the previous cell before announcing the new one, while the
        // container holding them keeps keyboard focus.
        let preserves_focus = navigation_target.states.includes(State::Focused)
            || container.states.includes(State::Focused);
        preserves_focus
            && (navigation_target.id == origin_state
                || ancestor_check(mirror, origin_state, navigation_target.id))
    }
}

// Only a native menu may claim focus through visibility.
fn accepts_focus(
    service: &AppQueries,
    focus: ReferenceObject<'_>,
    (event, state, is_on): (&AccessibleEvent<'_>, State, bool),
    window_current: bool,
) -> bool {
    let mirror = service.mirror();
    let same_bus = focus.sender == event.source.sender;
    match state {
        State::VisibleInScreen => {
            window_current && same_bus && super::gecko::menu_shown(service, event, focus)
        }
        State::Focused => {
            is_on
                && !(window_current && same_bus && preserves_paragraph(mirror, focus, event.source))
        }
        _ => false,
    }
}

// A cell of a completion popup does not take the focus from the entry that still types:
// the batch names it as the active descendant of a list outside the entry.
fn completion_focus(
    verification_batch: &Batch,
    mirror: &Mirror,
    focus: ReferenceObject<'_>,
    event: &AccessibleEvent<'_>,
) -> bool {
    let focused = event.turns(State::Focused, true);
    let Some(entry) =
        view_of(mirror, focus).filter(|_| focused && event.source.sender == focus.sender)
    else {
        return false;
    };
    if !(entry.states.includes(State::Editable)
        && entry.states.includes(State::Focused)
        && object_current(entry.states))
    {
        return false;
    }
    verification_batch.told().any(|(other, _)| {
        matches!(
            destination_of_event(&other),
            Some(DestinationDescendant::Object(target)) if target == event.source
        ) && mirror
            .id_of(other.source.sender, other.source.path)
            .is_none_or(|container| {
                container != entry.id && !ancestor_check(mirror, container, entry.id)
            })
    })
}

fn preserves_paragraph(
    mirror: &Mirror,
    focus: ReferenceObject<'_>,
    new_item: ReferenceObject<'_>,
) -> bool {
    let views = view_of(mirror, focus).zip(view_of(mirror, new_item));
    views.is_some_and(|(navigation_target, panel)| {
        paragraph_in_panel(mirror, navigation_target, panel)
    })
}

// Tell whether an event says nothing of the focus: it is internal, it belongs to a part of the
// current control, or its application has gone in the same batch and nobody can say what it is.
fn leaves_focus(
    service: &AppQueries,
    batch: &Batch,
    current: ReferenceObject<'_>,
    event: &AccessibleEvent<'_>,
) -> bool {
    let mirror = service.mirror();
    let sender = event.source.sender;
    mirror.application_layer(sender).is_none()
        || super::overview::is_internal_focus(event, service)
        || gtk_ancestor_claim(service, current, event)
        || completion_focus(batch, mirror, current, event)
}

// Keep a focused GTK child when its ancestor also claims focus.
fn gtk_ancestor_claim(
    service: &AppQueries,
    current: ReferenceObject<'_>,
    event: &AccessibleEvent<'_>,
) -> bool {
    let source = event.source;
    if !event.turns(State::Focused, true)
        || current.sender != source.sender
        || current.path == source.path
        || !service
            .label_of(source.sender)
            .as_ref()
            .is_some_and(LabelApplication::is_gtk)
    {
        return false;
    }
    let mirror = service.mirror();
    let views = view_of(mirror, current).zip(view_of(mirror, source));
    views.is_some_and(|(child, ancestor)| {
        child.states.includes(State::Focused)
            && !child.obsolete(option_flags::OBSOLETE_STATES)
            && object_current(child.states)
            && ancestor_check(mirror, ancestor.id, child.id)
    })
}

fn view_of<'a>(
    mirror: &'a Mirror,
    accessible_object: ReferenceObject<'_>,
) -> Option<ViewObject<'a>> {
    mirror.accessible_object(mirror.id_of(accessible_object.sender, accessible_object.path)?)
}

fn paragraph_in_panel(
    mirror: &Mirror,
    navigation_target: ViewObject<'_>,
    panel: ViewObject<'_>,
) -> bool {
    navigation_target.role == Role::Paragraph
        && panel.role == Role::PanelRoot
        && navigation_target.states.includes(State::Editable)
        && navigation_target.states.includes(State::Focused)
        && object_current(navigation_target.states)
        && ancestor_check(mirror, panel.id, navigation_target.id)
}

enum DestinationDescendant<'a> {
    Object(ReferenceObject<'a>),
    Blank,
}

fn destination_of_event<'a>(event: &AccessibleEvent<'a>) -> Option<DestinationDescendant<'a>> {
    let Happening::ActiveDescendant(Some(target)) = event.what else {
        return None;
    };
    let is_own = target.sender == event.source.sender;
    if target.path == PATH_NULL && (target.sender.is_empty() || is_own) {
        return Some(DestinationDescendant::Blank);
    }
    if !is_own || target.path == event.source.path {
        return None;
    }
    Some(DestinationDescendant::Object(target))
}

impl ReaderLoop {
    /// Tells whether the active descendant turned out to be in another window than its container.
    pub(super) fn is_descendant_elsewhere(&self) -> bool {
        let mirror = self.desk.live.service_ref().mirror();
        let container = self.announcement.descendant.origin_state();
        let focus = (self.desk.bus.as_str(), self.desk.path.as_str());
        container
            .and_then(|container| mirror.reference(container))
            .is_some_and(|container| is_in_another_window(mirror, container, focus))
    }

    /// Copies the last real or reading focus from the batch to the loop's buffers.
    pub(super) fn save_last_focus(&mut self) -> (u32, Option<Instant>, bool) {
        let service = self.desk.live.service_ref();
        let mirror = service.mirror();
        let mut allows_descendant = !self.window_of_focus_disabled();
        if !allows_descendant {
            self.announcement.descendant.origin_state = None;
        }
        let mut changes = 0_u32;
        let mut delivered_value = None;
        for (event, hour) in self.events.told() {
            self.announcement.overview.observe(&event, mirror, hour);
            if switcher_choice(&event, mirror).is_some() {
                self.announcement.last_focus.note_cut();
            }
            let focus = ReferenceObject {
                sender: self.desk.bus.as_str(),
                path: self.desk.path.as_str(),
            };
            if leaves_focus(service, &self.events, focus, &event) {
                continue;
            }
            let descendant = &mut self.announcement.descendant;
            let Some(new_item) = descendant.choose(&event, service, focus, &mut allows_descendant)
            else {
                continue;
            };
            // The same object again still hides the same control.
            if new_item != focus {
                self.announcement.displaced.note(
                    focused_object(mirror, focus),
                    focused_object(mirror, new_item),
                );
            }
            self.desk.bus.clear();
            let _ = self.desk.bus.write_str(new_item.sender);
            self.desk.path.clear();
            let _ = self.desk.path.write_str(new_item.path);
            changes = changes.saturating_add(1);
            delivered_value = Some(hour);
        }
        (changes, delivered_value, self.forget_cropped_focus())
    }

    // Leave a focus whose path does not fit, because its beginning would name another object, and
    // even let the keys of the real one be said. Its application is known if its name fits.
    fn forget_cropped_focus(&mut self) -> bool {
        let is_cropped = self.desk.bus.trimmed() || self.desk.path.trimmed();
        if is_cropped {
            self.announcement.descendant.origin_state = None;
            self.announcement.displaced.clear();
            if self.desk.bus.trimmed() {
                self.desk.bus.clear();
            }
            self.desk.path.clear();
        }
        is_cropped
    }
}

#[cfg(test)]
mod test_suite;
