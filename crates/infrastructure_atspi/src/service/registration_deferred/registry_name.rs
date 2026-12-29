//! The unique name of the registry that answers this session.

use infrastructure_dbus::MessageText;

use crate::applications::{sender_is, sender_of};
use crate::service::ServiceMirror;

/// Empty until the registry answers.
#[derive(Default)]
pub(in crate::service) struct RegistryName(String);

impl RegistryName {
    // Learn the name from an answer, which only the registry can send.
    pub(super) fn learn(&mut self, answer: &MessageText<'_>) {
        if let Some(sender) = sender_of(answer) {
            self.0.clear();
            self.0.push_str(sender);
        }
    }

    /// Whether nobody knows yet who the registry is.
    pub(in crate::service) const fn is_unknown(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether this name may be the one of the registry. Until it answers, any may.
    pub(in crate::service) fn may_be(&self, name: &str) -> bool {
        self.is_unknown() || self.0 == name
    }

    /// Whether a message comes from the registry, once it is known.
    pub(in crate::service) fn sends(&self, message: &MessageText<'_>) -> bool {
        !self.is_unknown() && sender_is(message, &self.0)
    }
}

impl ServiceMirror {
    /// Only this name is believed about the applications that leave the desktop.
    pub(crate) fn know_registry(&mut self, name: String) {
        self.registration_deferred.registry = RegistryName(name);
    }
}
