//! The objects that an application adds and removes with the signals of its cache.

use infrastructure_dbus::MessageText;

use super::Effect;
use crate::cache::{ElementCache, reference_from_signal};
#[cfg(target_os = "linux")]
use crate::mirror::table::option_flags;
use crate::mirror::{ErrorMirror, Mirror};

// Tell whether a signal talks about its sender. A direct connection does not name it.
fn is_own(correspondence: &MessageText<'_>, bus: &str) -> bool {
    let sender = correspondence.masthead().data_fields.sender;
    sender.is_none_or(|sender| sender.spoken_text().is_ok_and(|sender| sender == bus))
}

impl Mirror {
    // Add the object of a signal, which has to belong to the application that sends it.
    pub(super) fn add_from_signal(&mut self, correspondence: &MessageText<'_>) -> Effect {
        let Ok(element) = ElementCache::from_signal(correspondence) else {
            return Effect::Ignored;
        };
        if !is_own(correspondence, element.reference.name_bus) {
            return Effect::Ignored;
        }
        let (bus, path) = (
            element.reference.name_bus,
            element.reference.file_path.spoken_text(),
        );
        #[cfg(target_os = "linux")]
        let place = self.known_place(bus, path);
        match self.add_element(&element) {
            Ok(id) => {
                self.note_card(bus, path);
                #[cfg(target_os = "linux")]
                if let Some(application) = self.application_of(id) {
                    let role = domain::Role::from_value(element.role);
                    self.document_collection
                        .note_new_object(application, id, role);
                    // what is inside a container that moves changes its place too
                    let has_moved = place.is_some() && place != self.known_place(bus, path);
                    if has_moved {
                        // and a list of the document may lack it, also if it was empty
                        self.document_collection.invalidate(application);
                    }
                    if has_moved || crate::service::is_indexed(role) {
                        self.document_collection.note_addition(application);
                    }
                }
                Effect::Updated(id)
            }
            Err(ErrorMirror::ApplicationUnknown) => Effect::ApplicationUnknown,
            Err(_) => Effect::Ignored,
        }
    }

    // Note that the card of a signal is newer than the answers that are on their way.
    fn note_card(&mut self, bus: &str, path: &str) {
        let Some((table, _)) = self
            .application_layer(bus)
            .and_then(|application| self.table_and_shared(application))
        else {
            return;
        };
        if let Some(slot) = table.look_up(path).and_then(|slot| table.slot_mut(slot)) {
            slot.note_card();
        }
    }

    // The parent and the index of an object whose card is known.
    #[cfg(target_os = "linux")]
    fn known_place(&self, bus: &str, path: &str) -> Option<(u32, i32)> {
        self.slot_of(bus, path)
            .filter(|slot| !slot.has(option_flags::MARKER))
            .map(|slot| (slot.parent_node, slot.item_index))
    }

    // Remove the object of a signal, under the same condition.
    pub(super) fn remove_from_signal(&mut self, correspondence: &MessageText<'_>) -> Effect {
        let Ok(reference) = reference_from_signal(correspondence) else {
            return Effect::Ignored;
        };
        if !is_own(correspondence, reference.name_bus) {
            return Effect::Ignored;
        }
        self.remove_object(reference.name_bus, reference.file_path.spoken_text())
            .map_or(Effect::ObjectUnknown, Effect::DestroyedObject)
    }
}
