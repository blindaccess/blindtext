//! Holds a phrase that is ready while the role of an object around it is in doubt.

use std::time::{Duration, Instant};

use domain::ObjectId;
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::navigation_target::{Privacy, privacy_of};
use infrastructure_atspi::service::{ServiceMirror, StateBatchFocus};

use super::super::source::address_of;
use super::{LONGEST_ASKING, PendingRegion, restart_batch};

/// The wait before asking again when an answer left the role in doubt.
const NEXT_QUESTION: Duration = Duration::from_millis(50);

/// Whether a phrase waits to know that nothing around it is secret.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in super::super) enum Confirming {
    #[default]
    No,
    /// The question has not been sent.
    Waiting,
    Asking,
}

// The first of these objects with a role in doubt, in itself or around it.
fn in_doubt(mirror: &Mirror, objects: impl IntoIterator<Item = ObjectId>) -> Option<ObjectId> {
    let is_doubtful = |id: &ObjectId| {
        let view = mirror.accessible_object(*id);
        view.is_some_and(|view| !view.defunct()) && privacy_of(mirror, *id) == Privacy::InDoubt
    };
    objects.into_iter().find(is_doubtful)
}

impl PendingRegion {
    // Keep the phrase until the roles around it are known, and ask for them.
    pub(in super::super) fn confirm_public(&mut self, service: &mut ServiceMirror, now: Instant) {
        let Some((region, _)) = &self.ready else {
            return;
        };
        // the links of the phrase lent it their words
        let links = region.expansion.iter().flat_map(|links| links.objects);
        let around = [region.region, region.part];
        let doubtful = in_doubt(service.mirror(), around.into_iter().chain(links.flatten()));
        let Some(object) = doubtful else {
            self.stop_confirming(service);
            return;
        };
        // what was said would be about another moment
        if now.saturating_duration_since(self.arrival) >= LONGEST_ASKING {
            self.discard(service);
            return;
        }
        if self.confirming == Confirming::Asking && self.is_asking(service, now) {
            return;
        }
        self.confirming = Confirming::Waiting;
        if self.again.is_none_or(|when| now >= when) {
            self.ask_role(service, object);
        }
    }

    // Tell whether the answer is still on its way. After it there is a pause.
    fn is_asking(&mut self, service: &mut ServiceMirror, now: Instant) -> bool {
        let reply = self
            .batch
            .as_mut()
            .map(|batch| service.advance_batch_focus(batch));
        if matches!(reply, Some(Ok(StateBatchFocus::InProgress))) {
            return true;
        }
        self.again = Some(now + NEXT_QUESTION);
        false
    }

    // Ask for the roles from the object upwards, if the application has room.
    fn ask_role(&mut self, service: &mut ServiceMirror, object: ObjectId) {
        let Some(address) = address_of(service.mirror(), object) else {
            return;
        };
        if service.has_room_for_notices(address.as_reference().sender)
            && restart_batch(&mut self.batch, service, &address)
        {
            self.confirming = Confirming::Asking;
        }
    }

    // Nothing is in doubt any more.
    fn stop_confirming(&mut self, service: &mut ServiceMirror) {
        if self.confirming == Confirming::Asking
            && let Some(batch) = self.batch.as_mut()
        {
            service.cancel_batch_focus(batch);
        }
        if self.confirming != Confirming::No {
            (self.confirming, self.again) = (Confirming::No, None);
        }
    }

    // Tell whether the phrase cannot be said yet.
    pub(in super::super) fn is_held(&self) -> bool {
        self.confirming != Confirming::No
    }
}

#[cfg(test)]
mod tests {
    use domain::{Role, StateSet};
    use infrastructure_atspi::mirror::interfaces::Interfaces;

    use super::super::super::super::super::test_events::{declare_old, web_page};
    use super::*;

    const SENDER: &str = ":1.7";

    // A container whose role is asked again leaves its region in doubt, until it answers.
    #[test]
    fn a_region_in_an_unsure_container_is_in_doubt() {
        let mut mirror = web_page(SENDER, "/page", &["/panel"]);
        mirror
            .edit(SENDER, "/region")
            .unwrap()
            .index_card("", "", 0, Some((SENDER, "/panel")));
        for (path, role) in [("/panel", Role::Panel), ("/region", Role::Paragraph)] {
            let mut edited = mirror.edit(SENDER, path).unwrap();
            edited.role(role.input_value());
            edited.states(StateSet::default());
            edited.interfaces(Interfaces::default());
        }
        let region = mirror.id_of(SENDER, "/region").unwrap();
        assert_eq!(in_doubt(&mirror, [region; 2]), None);
        declare_old(&mut mirror, SENDER, "/panel", "accessible-role");
        assert_eq!(in_doubt(&mirror, [region; 2]), Some(region));
        for role in [Role::FieldOfPassword, Role::Panel] {
            let question = mirror.new_question();
            mirror.expect_answers(question, SENDER, "/panel");
            let mut edited = mirror.edit(SENDER, "/panel").unwrap();
            edited.role(role.input_value());
            assert_eq!(in_doubt(&mirror, [region; 2]), None);
            let is_public = privacy_of(&mirror, region) == Privacy::Public;
            assert_eq!(is_public, role == Role::Panel);
        }
    }
}
