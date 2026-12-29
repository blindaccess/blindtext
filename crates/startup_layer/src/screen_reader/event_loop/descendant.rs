//! A container with focus can direct the reading focus to its active descendant.

use std::fmt::Write as _;
use std::time::Instant;

use domain::{ObjectId, Role, State, object_current};
use infrastructure_atspi::batch_events::BatchEvents;
use infrastructure_atspi::input_event::{AtspiEvent, ReferenceObject};
use infrastructure_atspi::mirror::{Mirror, ViewObject, table::option_flags};
use infrastructure_atspi::navigation_target::HEIGHT_MAXIMUM;
use infrastructure_atspi::service::{LabelApplication, ServiceMirror};
use infrastructure_atspi::variants::{DataVariant, classify};

use super::ReaderLoop;
use super::displaced_focus::focused_object;
use super::source_items::app_switcher::switcher_choice;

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
        input_event: &AtspiEvent<'a>,
        service: &ServiceMirror,
        current_item: ReferenceObject<'_>,
        allows_descendant: &mut bool,
    ) -> Option<ReferenceObject<'a>> {
        let mirror = service.mirror();
        match (
            input_event.class_kind,
            input_event.value_type,
            input_event.detail,
        ) {
            ("Object", "StateChanged", "focused" | "showing")
                if accepts_focus(service, current_item, input_event, *allows_descendant) =>
            {
                self.origin_state = None;
                *allows_descendant = true;
                Some(input_event.accessible_object)
            }
            ("Object", "StateChanged", "focused") if input_event.data1 == 0 => {
                if self.origin_state.is_some()
                    && self.origin_state
                        == mirror.id_of(
                            input_event.accessible_object.sender,
                            input_event.accessible_object.file_path,
                        )
                {
                    self.origin_state = None;
                }
                None
            }
            ("Object", "ActiveDescendantChanged", _) if *allows_descendant => {
                self.choose_descendant(input_event, mirror, current_item)
            }
            _ => None,
        }
    }

    fn choose_descendant<'a>(
        &mut self,
        input_event: &AtspiEvent<'a>,
        mirror: &Mirror,
        current_item: ReferenceObject<'_>,
    ) -> Option<ReferenceObject<'a>> {
        let destination = destination_of_event(input_event)?;
        let origin_state = mirror.id_of(
            input_event.accessible_object.sender,
            input_event.accessible_object.file_path,
        )?;
        if !self.allows(mirror, origin_state, current_item) {
            return None;
        }
        match destination {
            DestinationDescendant::Object(accessible_object) => {
                self.origin_state = Some(origin_state);
                Some(accessible_object)
            }
            DestinationDescendant::Blank => {
                self.origin_state = None;
                Some(input_event.accessible_object)
            }
        }
    }

    fn allows(
        &self,
        mirror: &Mirror,
        origin_state: ObjectId,
        current_item: ReferenceObject<'_>,
    ) -> bool {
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
            .id_of(current_item.sender, current_item.file_path)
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
    service: &ServiceMirror,
    current_item: ReferenceObject<'_>,
    input_event: &AtspiEvent<'_>,
    window_current: bool,
) -> bool {
    let mirror = service.mirror();
    let same_bus = current_item.sender == input_event.accessible_object.sender;
    if input_event.detail == "showing" {
        return window_current
            && same_bus
            && super::gecko::menu_shown(service, input_event, current_item);
    }
    input_event.data1 == 1
        && !(window_current
            && same_bus
            && preserves_paragraph(mirror, current_item, input_event.accessible_object))
}

// A cell of a completion popup does not take the focus from the entry that still types:
// the batch names it as the active descendant of a list outside the entry.
fn completion_focus(
    verification_batch: &BatchEvents,
    mirror: &Mirror,
    current_item: ReferenceObject<'_>,
    input_event: &AtspiEvent<'_>,
) -> bool {
    let focused = (
        input_event.class_kind,
        input_event.value_type,
        input_event.detail,
        input_event.data1,
    ) == ("Object", "StateChanged", "focused", 1);
    let Some(entry) = view_of(mirror, current_item)
        .filter(|_| focused && input_event.accessible_object.sender == current_item.sender)
    else {
        return false;
    };
    if !(entry.states.includes(State::Editable)
        && entry.states.includes(State::Focused)
        && object_current(entry.states))
    {
        return false;
    }
    verification_batch
        .displayable_with_time()
        .any(|(other, _, _)| {
            (other.class_kind, other.value_type) == ("Object", "ActiveDescendantChanged")
                && matches!(
                    destination_of_event(&other),
                    Some(DestinationDescendant::Object(target))
                        if target == input_event.accessible_object
                )
                && mirror
                    .id_of(
                        other.accessible_object.sender,
                        other.accessible_object.file_path,
                    )
                    .is_none_or(|container| {
                        container != entry.id && !ancestor_check(mirror, container, entry.id)
                    })
        })
}

fn preserves_paragraph(
    mirror: &Mirror,
    current_item: ReferenceObject<'_>,
    new_item: ReferenceObject<'_>,
) -> bool {
    let views = view_of(mirror, current_item).zip(view_of(mirror, new_item));
    views.is_some_and(|(navigation_target, panel)| {
        paragraph_in_panel(mirror, navigation_target, panel)
    })
}

// Tell whether an event says nothing of the focus: it is internal, it belongs to a part of the
// current control, or its application has gone in the same batch and nobody can say what it is.
fn leaves_focus(
    service: &ServiceMirror,
    batch: &BatchEvents,
    current: ReferenceObject<'_>,
    event: &AtspiEvent<'_>,
) -> bool {
    let mirror = service.mirror();
    let sender = event.accessible_object.sender;
    mirror.application_layer(sender).is_none()
        || super::overview::is_internal_focus(event, service)
        || gtk_ancestor_claim(service, current, event)
        || completion_focus(batch, mirror, current, event)
}

// Keep a focused GTK child when its ancestor also claims focus.
fn gtk_ancestor_claim(
    service: &ServiceMirror,
    current: ReferenceObject<'_>,
    event: &AtspiEvent<'_>,
) -> bool {
    let source = event.accessible_object;
    if (
        event.class_kind,
        event.value_type,
        event.detail,
        event.data1,
    ) != ("Object", "StateChanged", "focused", 1)
        || current.sender != source.sender
        || current.file_path == source.file_path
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
    mirror.accessible_object(mirror.id_of(accessible_object.sender, accessible_object.file_path)?)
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

fn destination_of_event<'a>(input_event: &AtspiEvent<'a>) -> Option<DestinationDescendant<'a>> {
    let DataVariant::Reference(reference) = classify(&input_event.input_value).ok()? else {
        return None;
    };
    let file_path = reference.file_path.spoken_text();
    if file_path == "/org/a11y/atspi/null"
        && (reference.name_bus.is_empty()
            || reference.name_bus == input_event.accessible_object.sender)
    {
        return Some(DestinationDescendant::Blank);
    }
    if reference.name_bus != input_event.accessible_object.sender
        || file_path == input_event.accessible_object.file_path
    {
        return None;
    }
    Some(DestinationDescendant::Object(ReferenceObject {
        sender: reference.name_bus,
        file_path,
    }))
}

pub(super) fn ancestor_check(mirror: &Mirror, ancestor: ObjectId, mut child: ObjectId) -> bool {
    for _ in 0..HEIGHT_MAXIMUM {
        let Some(parent_node) = mirror
            .accessible_object(child)
            .filter(|view| !view.obsolete(option_flags::OBSOLETE_PARENT))
            .and_then(|view| view.parent_node)
        else {
            return false;
        };
        if parent_node == ancestor {
            return true;
        }
        child = parent_node;
    }
    false
}

impl ReaderLoop {
    /// Copies the last real or reading focus from the batch to the loop's buffers.
    pub(super) fn save_last_focus(&mut self) -> (u32, Option<Instant>, bool) {
        let service = self.live.service_ref();
        let mirror = service.mirror();
        let mut allows_descendant = !self.window_of_focus_disabled();
        if !allows_descendant {
            self.announcement.descendant.origin_state = None;
        }
        let mut changes = 0_u32;
        let mut delivered_value = None;
        for (input_event, _, hour) in self.verification_batch.displayable_with_time() {
            self.announcement
                .overview
                .observe(&input_event, mirror, hour);
            if switcher_choice(&input_event, mirror).is_some() {
                self.announcement.last_focus.note_cut();
            }
            let current_item = ReferenceObject {
                sender: self.bus.as_str(),
                file_path: self.file_path.as_str(),
            };
            if leaves_focus(
                service,
                &self.verification_batch,
                current_item,
                &input_event,
            ) {
                continue;
            }
            let descendant = &mut self.announcement.descendant;
            let Some(new_item) =
                descendant.choose(&input_event, service, current_item, &mut allows_descendant)
            else {
                continue;
            };
            // The same object again still hides the same control.
            if new_item != current_item {
                self.announcement.displaced.note(
                    focused_object(mirror, current_item),
                    focused_object(mirror, new_item),
                );
            }
            self.bus.clear();
            let _ = self.bus.write_str(new_item.sender);
            self.file_path.clear();
            let _ = self.file_path.write_str(new_item.file_path);
            changes = changes.saturating_add(1);
            delivered_value = Some(hour);
        }
        (changes, delivered_value, self.forget_cropped_focus())
    }

    // Leave a focus whose path does not fit, because its beginning would name another object, and
    // even let the keys of the real one be said. Its application is known if its name fits.
    fn forget_cropped_focus(&mut self) -> bool {
        let is_cropped = self.bus.trimmed() || self.file_path.trimmed();
        if is_cropped {
            self.announcement.descendant.origin_state = None;
            self.announcement.displaced.clear();
            if self.bus.trimmed() {
                self.bus.clear();
            }
            self.file_path.clear();
        }
        is_cropped
    }
}

#[cfg(test)]
mod test_suite;
