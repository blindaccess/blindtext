//! Holds announcements of objects that the mirror does not know yet.
//!
//! Some providers announce from an object that no other event mentions, like the workspace notice
//! of niri. The reader asks for its role first, so that a password field stays silent.

use domain::{ClassAnnouncement, Role, object_current};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::{Mirror, table::option_flags};
use infrastructure_atspi::service::{BatchFocus, ServiceMirror, StateBatchFocus};

use super::super::live_regions::{Address, restart_batch};
use super::{Phrase, allows_provider_text};

/// How many announcements can wait for a role at once.
const MAXIMUM_WAITING: usize = 4;

struct Waiting {
    source: Address,
    phrase: Phrase,
    class_kind: ClassAnnouncement,
}

#[derive(Default)]
struct Slot {
    waiting: Option<Waiting>,
    batch: Option<BatchFocus>,
}

/// Announcements that wait for the role of their object.
#[derive(Default)]
pub(in super::super::super) struct UnknownSources {
    slots: [Slot; MAXIMUM_WAITING],
}

impl UnknownSources {
    // Ask for the role of the object and keep its text meanwhile. An urgent one takes the place of a
    // polite one. Tells whether nothing was lost.
    pub(super) fn hold(
        &mut self,
        service: &mut ServiceMirror,
        source: &Address,
        (phrase, class_kind): (Phrase, ClassAnnouncement),
    ) -> bool {
        let urgent = ClassAnnouncement::AnnouncementAssertive;
        let is_polite = |waiting: &Waiting| waiting.class_kind != urgent;
        let is_full = self.slots.iter().all(|slot| slot.waiting.is_some());
        let place = self.slots.iter_mut().find(|slot| {
            let waiting = slot.waiting.as_ref();
            waiting.is_none_or(|waiting| is_full && class_kind == urgent && is_polite(waiting))
        });
        let Some(slot) = place else {
            return false;
        };
        slot.waiting = None;
        if restart_batch(&mut slot.batch, service, source) {
            slot.waiting = Some(Waiting {
                source: *source,
                phrase,
                class_kind,
            });
        }
        !is_full && slot.waiting.is_some()
    }

    // Return the next announcement whose object proved to be public.
    pub(super) fn next_ready(
        &mut self,
        service: &mut ServiceMirror,
    ) -> Option<(Phrase, ClassAnnouncement)> {
        self.slots
            .iter_mut()
            .filter(|slot| slot.waiting.is_some())
            .find_map(|slot| slot.advance(service))
    }

    // Forget what waits for a connection that is gone.
    pub(super) fn discard(&mut self, service: &mut ServiceMirror) {
        for slot in &mut self.slots {
            slot.waiting = None;
            if let Some(batch) = slot.batch.as_mut() {
                service.cancel_batch_focus(batch);
            }
        }
    }
}

impl Slot {
    // Advance the request without waiting for the provider.
    fn advance(&mut self, service: &mut ServiceMirror) -> Option<(Phrase, ClassAnnouncement)> {
        if let Some(batch) = self.batch.as_mut()
            && matches!(
                service.advance_batch_focus(batch),
                Ok(StateBatchFocus::InProgress)
            )
        {
            return None;
        }
        let waiting = self.waiting.take()?;
        allows_provider_text(service.mirror(), waiting.source.as_reference())
            .then_some((waiting.phrase, waiting.class_kind))
    }
}

// Tell whether the mirror still has to learn the role of the object.
pub(super) fn role_missing(mirror: &Mirror, source: ReferenceObject<'_>) -> bool {
    mirror
        .id_de(source.sender, source.file_path)
        .and_then(|id| mirror.accessible_object(id))
        .is_none_or(|view| {
            object_current(view.states)
                && (view.obsolete(option_flags::OBSOLETE_ROLE) || view.role == Role::Unknown)
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use domain::{Role, State, StateSet};
    use infrastructure_atspi::input_event::ReferenceObject;
    use infrastructure_atspi::mirror::interfaces::Interfaces;
    use infrastructure_atspi::mirror::{LimitsMirror, Mirror};

    use super::{allows_provider_text, role_missing};

    // Only an object without a role is asked about; a password is known and stays silent.
    #[test]
    fn only_an_object_without_a_role_is_asked_about() {
        let mut mirror = Mirror::new_item(LimitsMirror {
            applications: 1,
            objects_per_application: 8,
            bytes_arena: 4096,
        })
        .unwrap();
        let sender = ":1.7";
        mirror.register_application(sender).unwrap();
        let mut states = StateSet::default();
        states.insert_item(State::VisibleInScreen);
        for (path, role) in [
            ("/label", Role::Caption),
            ("/password", Role::FieldOfPassword),
        ] {
            let mut object = mirror.edit(sender, path).unwrap();
            object.index_card("", "", 0, Some((sender, "/org/a11y/atspi/null")));
            object.role(role.input_value());
            object.states(states);
            object.interfaces(Interfaces::default());
        }
        let reference = |file_path| ReferenceObject { sender, file_path };
        assert!(role_missing(&mirror, reference("/new")));
        assert!(!role_missing(&mirror, reference("/label")));
        assert!(!role_missing(&mirror, reference("/password")));
        assert!(!allows_provider_text(&mirror, reference("/new")));
        assert!(!allows_provider_text(&mirror, reference("/password")));
    }
}
