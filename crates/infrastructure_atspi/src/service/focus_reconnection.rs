//! First focus of the new session while the registry still lists the applications.

use std::time::{Duration, Instant};

use infrastructure_dbus::MessageText;

use crate::event_channel::EventRaw;
use crate::event_filter::must_decode;
use crate::input_event::{AtspiEvent, decode_event};
use crate::mirror::Mirror;

use super::ServiceMirror;

/// How long a focus stays worth replaying while its application registers.
const FOCUS_WINDOW: Duration = Duration::from_millis(250);

#[derive(Default)]
pub(super) struct FocusInReconnection {
    pending: Option<EventRaw>,
    discovering: bool,
    awaiting_registration: bool,
}

impl FocusInReconnection {
    pub(super) fn begin_state(&mut self) {
        self.pending = None;
        self.discovering = true;
    }

    pub(super) const fn complete(&mut self) {
        self.discovering = false;
    }

    // Keep one focus while the sender joins the desktop.
    fn observe(&mut self, correspondence: &MessageText<'_>, hour: Instant, known: bool) {
        if known && self.pending.is_none() {
            return;
        }
        // Skip unrelated signals before decoding the body.
        let member = correspondence.masthead().data_fields.member;
        if !matches!(
            member.and_then(|name| name.spoken_text().ok()),
            Some("StateChanged" | "Focus")
        ) {
            return;
        }
        let Ok(input_event) = decode_event(correspondence) else {
            return;
        };
        if !input_event.accessible_object.sender.starts_with(':') {
            return;
        }
        if input_event.is_gain_of_focus() {
            self.awaiting_registration = !self.discovering;
            self.pending = if known {
                None
            } else {
                EventRaw::for_confirm(correspondence.bytes(), hour)
            };
        } else if self.lost_the_focus(&input_event) {
            self.pending = None;
        }
    }

    fn lost_the_focus(&self, input_event: &AtspiEvent<'_>) -> bool {
        (
            input_event.class_kind,
            input_event.value_type,
            input_event.detail,
            input_event.data1,
        ) == ("Object", "StateChanged", "focused", 0)
            && self.pending.as_ref().is_some_and(|navigation_target| {
                navigation_target
                    .correspondence()
                    .is_ok_and(|correspondence| {
                        decode_event(&correspondence).is_ok_and(|pending| {
                            pending.accessible_object == input_event.accessible_object
                        })
                    })
            })
    }

    // Replay only after registration and within the live focus window.
    fn record(&mut self, mirror: &Mirror, currently: Instant) -> Option<EventRaw> {
        let navigation_target = self.pending.as_ref()?;
        if self.awaiting_registration
            && currently.saturating_duration_since(navigation_target.delivered_value())
                >= FOCUS_WINDOW
        {
            self.pending = None;
            return None;
        }
        let original = navigation_target.correspondence().ok()?;
        let input_event = decode_event(&original).ok()?;
        if mirror
            .application_layer(input_event.accessible_object.sender)
            .is_some()
        {
            self.pending.take()
        } else {
            if !self.discovering && !self.awaiting_registration {
                self.pending = None;
            }
            None
        }
    }
}

impl ServiceMirror {
    pub(super) fn present_or_rescue(
        &mut self,
        correspondence: &MessageText<'_>,
        delivered_value: Option<Instant>,
    ) -> bool {
        let known = must_decode(&self.mirror, correspondence);
        if let Some(hour) = delivered_value {
            self.focus_reconnection.observe(correspondence, hour, known);
        }
        known
    }

    pub(crate) fn take_focus_in_reconnection(&mut self) -> Option<EventRaw> {
        self.focus_reconnection.record(&self.mirror, Instant::now())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::{Duration, FocusInReconnection, Instant, MessageText, Mirror, decode_event};
    use crate::mirror::LimitsMirror;
    use crate::tests_common::input_event;

    fn observe(
        navigation_target: &mut FocusInReconnection,
        bus: &str,
        active_state: i32,
        known: bool,
    ) -> Instant {
        let bytes = input_event(
            "Object",
            bus,
            "/org/a11y/atspi/accessible/3",
            "StateChanged",
            "focused",
            active_state,
            None,
        );
        let hour = Instant::now();
        navigation_target.observe(&MessageText::decode_message(&bytes).unwrap(), hour, known);
        hour
    }

    // A web process can focus a link before desktop registration.
    #[test]
    fn rescues_fresh_focus_after_registration() {
        let mut mirror = Mirror::new_item(LimitsMirror::default()).unwrap();
        mirror.register_application(":1.4").unwrap();
        let empty = Mirror::new_item(LimitsMirror::default()).unwrap();
        for (age, rescued) in [(249, true), (250, false)] {
            let mut navigation_target = FocusInReconnection::default();
            let hour = observe(&mut navigation_target, ":1.4", 1, false);
            assert!(navigation_target.record(&empty, hour).is_none());
            let later = hour + Duration::from_millis(age);
            let restored = navigation_target.record(&mirror, later);
            assert_eq!(
                restored.map(|event| event.delivered_value()),
                rescued.then_some(hour)
            );
            assert!(navigation_target.record(&mirror, later).is_none());
        }
    }

    #[test]
    fn keeps_last_focus_until_its_application_is_known() {
        let mut mirror = Mirror::new_item(LimitsMirror::default()).unwrap();
        let mut navigation_target = FocusInReconnection::default();
        navigation_target.begin_state();
        observe(&mut navigation_target, ":1.3", 1, false);
        assert!(navigation_target.record(&mirror, Instant::now()).is_none());
        let hour = observe(&mut navigation_target, ":1.4", 1, false);
        mirror.register_application(":1.3").unwrap();
        assert!(navigation_target.record(&mirror, Instant::now()).is_none());
        mirror.register_application(":1.4").unwrap();
        navigation_target.complete();

        let restored = navigation_target.record(&mirror, Instant::now()).unwrap();
        assert_eq!(restored.delivered_value(), hour);
        assert!(restored.rescued());
        let correspondence = restored.correspondence().unwrap();
        assert_eq!(
            decode_event(&correspondence)
                .unwrap()
                .accessible_object
                .sender,
            ":1.4"
        );
        assert!(navigation_target.record(&mirror, Instant::now()).is_none());
    }

    #[test]
    fn discards_lost_raised_or_unknown_application_focus() {
        let mut mirror = Mirror::new_item(LimitsMirror::default()).unwrap();
        let mut navigation_target = FocusInReconnection::default();
        navigation_target.begin_state();
        observe(&mut navigation_target, ":1.3", 1, false);
        observe(&mut navigation_target, ":1.3", 0, false);
        assert!(navigation_target.pending.is_none());

        observe(&mut navigation_target, ":1.3", 1, false);
        observe(&mut navigation_target, ":1.4", 1, true);
        assert!(navigation_target.pending.is_none());

        observe(&mut navigation_target, ":1.3", 1, false);
        navigation_target.complete();
        assert!(navigation_target.record(&mirror, Instant::now()).is_none());
        mirror.register_application(":1.3").unwrap();
        assert!(navigation_target.record(&mirror, Instant::now()).is_none());
    }
}
