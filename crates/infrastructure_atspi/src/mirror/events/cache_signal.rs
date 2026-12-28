//! The objects that an application adds and removes with the signals of its cache.

use infrastructure_dbus::MessageText;

use super::Effect;
use crate::cache::{ElementCache, reference_from_signal};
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
        match self.add_element(&element) {
            Ok(id) => {
                #[cfg(target_os = "linux")]
                if let Some(application) = self.application_of(id) {
                    let role = domain::Role::from_value(element.role);
                    self.document_collection
                        .note_new_object(application, id, role);
                    if crate::service::is_indexed(role) {
                        self.document_collection.note_addition(application);
                    }
                }
                Effect::Updated(id)
            }
            Err(ErrorMirror::ApplicationUnknown) => Effect::ApplicationUnknown,
            Err(_) => Effect::Ignored,
        }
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
