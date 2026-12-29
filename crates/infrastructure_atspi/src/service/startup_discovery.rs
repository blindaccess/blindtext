//! The applications that are already open when the reader starts.
//!
//! Each one that answers is taken whole. One that hangs would hold the reader for its deadline, so all
//! of them are asked at once, and the silent ones come in later, while the reader already works.

use std::time::Duration;

use infrastructure_dbus::EndRequest;

use crate::access_path::{AccessibleObject, list_applications};

use super::deferred_registration::StepAddition;
use super::{ErrorAtspi, ServiceMirror};

impl ServiceMirror {
    /// Takes the applications of the desktop. The ones that do not answer in this time are left for
    /// the following rounds.
    ///
    /// # Errors
    /// The applications could not be listed.
    pub fn discover_within(&mut self, patience: Duration) -> Result<(), ErrorAtspi> {
        let applications = list_applications(&mut self.bus)?;
        self.welcome(&applications, patience);
        Ok(())
    }

    /// Takes these applications, first the ones that answer.
    pub fn welcome(&mut self, applications: &[AccessibleObject], patience: Duration) {
        let answered = self.who_answers(applications, patience);
        for (application, _) in applications.iter().zip(&answered).filter(|(_, it)| **it) {
            self.incorporate(application);
        }
        for (application, _) in applications.iter().zip(&answered).filter(|(_, it)| !**it) {
            self.detect_application(&application.sender, false);
        }
    }

    // Ask every application the same at once. An error is an answer too.
    fn who_answers(&mut self, applications: &[AccessibleObject], patience: Duration) -> Vec<bool> {
        let questions: Vec<_> = applications
            .iter()
            .map(|application| StepAddition::Toolkit.request(&application.sender))
            .collect();
        let mut answered = vec![false; applications.len()];
        // without the connection nobody has answered, and the loop is who mends it
        let _ = self.bus.call_batch(&questions, patience, |index, end, _| {
            if let Some(answer) = answered.get_mut(index) {
                *answer = matches!(end, EndRequest::Response | EndRequest::ErrorRemote);
            }
        });
        answered
    }

    /// A signal from an application the mirror does not know, or its `Ready`: it is added, unless
    /// it has already failed before.
    pub(super) fn detect_application(&mut self, bus: &str, cache_list: bool) {
        if cache_list {
            // With the cache ready, it is tried again even if it failed before.
            self.without_cache.retain(|b| b != bus);
        }
        if self.without_cache.iter().any(|b| b == bus) {
            return;
        }
        if self.mirror.application_layer(bus).is_some() {
            if cache_list && !self.deferred_registration.incorporating(bus) {
                self.schedule_reload_cache(bus);
            }
        } else if self.mirror.register_application(bus).is_ok() {
            self.deferred_registration.schedule(bus);
        }
    }
}
