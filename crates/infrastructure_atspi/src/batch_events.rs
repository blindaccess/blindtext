//! Event batch: gathers what is in the channel, applies it in arrival order and delivers it for
//! presentation from highest to lowest priority, without those a newer one overrides.
//!
//! Everything is applied to the mirror in the order it arrived, so that the state ends the same as
//! with the single event. The discarding only removes from the presentation what is no longer worth
//! saying: the focus that left, the state that changed again. The slots are reserved when the batch
//! is created; there are no allocations afterwards.

use std::cmp::Reverse;
use std::time::Instant;

use application_layer::queries::EVENTS_PER_BATCH;
use domain::{AccessibleEvent, ReferenceObject};
use infrastructure_dbus::MessageText;

use crate::event_channel::{EventRaw, InputChannel, LossEvents, ReceiverEvents};
use crate::event_discard::{KeyEvent, Pending, Priority, discard_cancelled, precedence};
use crate::input_event::{AtspiEvent, decode_event};
use crate::translated_event::translate;

/// Empty key for the slots not yet in use.
const KEY_EMPTIES: KeyEvent<'static> = KeyEvent {
    accessible_object: ReferenceObject {
        sender: "",
        path: "",
    },
    class_kind: "",
    value_type: "",
    detail: "",
    data1: 0,
};

/// What happened to the events of the last batch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BatchReport {
    /// Messages taken out of the channel.
    pub incoming: usize,
    /// Bytes that do not form a valid message.
    pub malformed_state: usize,
    /// Events the filter left out, because they come from an application the mirror does not know.
    pub filtered_items: usize,
    /// Events that a newer one overrode before they were presented.
    pub voided: usize,
    /// Events left to present.
    pub displayable: usize,
}

/// Input applied to the mirror in channel order.
pub enum InputBatch<'a> {
    MessageText(&'a MessageText<'a>),
    Rescue(&'a MessageText<'a>),
    Loss(&'a LossEvents),
}

/// The slots of a batch and the presentation order of the last one.
pub struct BatchEvents {
    events: Vec<InputChannel>,
    /// Priority and position in `events` of each event to present, already sorted.
    order: Vec<(Priority, usize)>,
    rescued_focus: Option<usize>,
}

impl Default for BatchEvents {
    fn default() -> Self {
        Self::new()
    }
}

impl BatchEvents {
    // Report whether the batch lost events that the given application may have sent.
    pub(crate) fn lost_events_of(&self, bus: &str) -> bool {
        self.events.iter().any(|entry| match entry {
            InputChannel::Loss(loss) => loss.emitter().is_none_or(|emitter| emitter == bus),
            InputChannel::EventValue(_) => false,
        })
    }

    /// Reserves the slots at once.
    #[must_use]
    pub fn new() -> Self {
        Self {
            events: Vec::with_capacity(EVENTS_PER_BATCH),
            order: Vec::with_capacity(EVENTS_PER_BATCH),
            rescued_focus: None,
        }
    }

    /// Empties the batch and fills it with what is in the channel, up to `EVENTS_PER_BATCH`. Returns
    /// how many it took.
    pub fn populate(&mut self, receiver: &mut ReceiverEvents) -> usize {
        self.fill_with_rescue(receiver, None)
    }

    pub(crate) fn fill_with_rescue(
        &mut self,
        receiver: &mut ReceiverEvents,
        rescued: Option<EventRaw>,
    ) -> usize {
        self.clear_out();
        if let Some(input_event) = rescued {
            self.events.push(InputChannel::EventValue(input_event));
        }
        while self.events.len() < EVENTS_PER_BATCH {
            let Some(input_event) = receiver.following() else {
                break;
            };
            self.events.push(input_event);
        }
        self.events.len()
    }

    /// Adds an event by hand; if the batch is full, it returns it.
    ///
    /// # Errors
    /// The batch already has `EVENTS_PER_BATCH` events.
    // The error returns the whole slot on purpose: this way no memory is allocated on failure
    #[allow(clippy::result_large_err)]
    pub fn add_to_end(&mut self, input_event: EventRaw) -> Result<(), EventRaw> {
        if self.events.len() >= EVENTS_PER_BATCH {
            return Err(input_event);
        }
        self.events.push(InputChannel::EventValue(input_event));
        Ok(())
    }

    fn clear_out(&mut self) {
        self.events.clear();
        self.order.clear();
        self.rescued_focus = None;
    }

    /// Applies the inputs in arrival order and builds the presentation order. Loss notices and
    /// cache messages (additions, removals) are not presented.
    pub fn sort_items(&mut self, mut apply: impl FnMut(InputBatch<'_>) -> bool) -> BatchReport {
        self.sort_with_time(|input_entry, _| apply(input_entry))
    }

    pub(crate) fn sort_with_time(
        &mut self,
        mut apply: impl FnMut(InputBatch<'_>, Option<Instant>) -> bool,
    ) -> BatchReport {
        self.order.clear();
        self.rescued_focus = None;
        let mut summary = BatchReport::default();
        let mut pending_items = [Pending {
            keycode: KEY_EMPTIES,
            current_state: false,
        }; EVENTS_PER_BATCH];
        let mut positions = [0_usize; EVENTS_PER_BATCH];
        let mut how_many = 0_usize;
        for (item_position, input_entry) in self.events.iter().enumerate() {
            let Some(input_event) = apply_input(input_entry, &mut apply, &mut summary) else {
                continue;
            };
            if input_entry.input_event().is_some_and(EventRaw::rescued) {
                self.rescued_focus = Some(item_position);
                continue;
            }
            if self.rescued_focus.is_some() && input_event.is_gain_of_focus() {
                self.rescued_focus = None;
            }
            let keycode = KeyEvent::from(&input_event);
            // The batch never has more than `EVENTS_PER_BATCH` events, so there is always room.
            let (Some(preceding), Some(place)) = (
                pending_items.get_mut(..how_many),
                positions.get_mut(how_many),
            ) else {
                break;
            };
            summary.voided += discard_cancelled(preceding, &keycode);
            *place = item_position;
            if let Some(slot_index) = pending_items.get_mut(how_many) {
                *slot_index = Pending {
                    keycode,
                    current_state: true,
                };
            }
            how_many += 1;
        }
        Self::sort_displayable(&mut self.order, &pending_items[..how_many], &positions);
        summary.displayable = self.order.len();
        summary
    }

    fn sort_displayable(
        order: &mut Vec<(Priority, usize)>,
        pending_items: &[Pending<'_>],
        positions: &[usize],
    ) {
        for (pending, item_position) in pending_items.iter().zip(positions) {
            if pending.current_state {
                order.push((precedence(&pending.keycode), *item_position));
            }
        }
        // From highest to lowest priority; with equal priority, the one that arrived first.
        order.sort_unstable_by_key(|&(precedence, item_position)| {
            (Reverse(precedence), item_position)
        });
    }

    /// Last focus diverted to the reserve that still needs the provider's confirmation.
    #[must_use]
    pub(crate) fn rescued_focus(&self) -> Option<(ReferenceObject<'_>, Instant)> {
        let raw_bytes = self.events.get(self.rescued_focus?)?.input_event()?;
        let correspondence = raw_bytes.correspondence().ok()?;
        let input_event = decode_event(&correspondence).ok()?;
        Some((input_event.accessible_object, raw_bytes.delivered_value()))
    }

    /// Whether the batch replaced the recovered focus or removed that object from focus.
    #[must_use]
    pub(crate) fn handoff_focus_after(
        &self,
        accessible_object: ReferenceObject<'_>,
        hour: Instant,
    ) -> bool {
        self.displayable_with_time()
            .any(|(input_event, _, delivered_value)| {
                delivered_value > hour
                    && (input_event.is_gain_of_focus()
                        || (input_event.accessible_object == accessible_object
                            && (
                                input_event.class_kind,
                                input_event.value_type,
                                input_event.detail,
                                input_event.data1,
                            ) == ("Object", "StateChanged", "focused", 0)))
            })
    }

    /// The events to present from the last call to [`Self::sort_items`], in their order.
    #[cfg(test)]
    pub(crate) fn displayable(&self) -> impl Iterator<Item = (AtspiEvent<'_>, Priority)> {
        self.order
            .iter()
            .filter_map(|&(precedence, item_position)| {
                let raw_bytes = self.events.get(item_position)?.input_event()?;
                let correspondence = raw_bytes.correspondence().ok()?;
                let input_event = decode_event(&correspondence).ok()?;
                Some((input_event, precedence))
            })
    }

    /// The time when the bus loop received the last event of a full batch. When that is delayed,
    /// the time of what is being handled is that one, not the clock's.
    #[must_use]
    pub(crate) fn backlog_clock(&self) -> Option<Instant> {
        if self.events.len() < EVENTS_PER_BATCH {
            return None;
        }
        self.events
            .iter()
            .rev()
            .find_map(InputChannel::input_event)
            .map(EventRaw::delivered_value)
    }

    /// What the events of the batch tell, in the order in which it matters, and when each one came.
    pub(crate) fn told(&self) -> impl Iterator<Item = (AccessibleEvent<'_>, Instant)> {
        self.displayable_with_time()
            .map(|(event, _, received)| (translate(&event), received))
    }

    /// The events to present with the time the bus loop received them, in order.
    pub(crate) fn displayable_with_time(
        &self,
    ) -> impl Iterator<Item = (AtspiEvent<'_>, Priority, Instant)> {
        self.order
            .iter()
            .filter_map(|&(precedence, item_position)| {
                let raw_bytes = self.events.get(item_position)?.input_event()?;
                let correspondence = raw_bytes.correspondence().ok()?;
                let input_event = decode_event(&correspondence).ok()?;
                Some((input_event, precedence, raw_bytes.delivered_value()))
            })
    }
}

fn apply_input<'a>(
    input_entry: &'a InputChannel,
    apply: &mut impl FnMut(InputBatch<'_>, Option<Instant>) -> bool,
    summary: &mut BatchReport,
) -> Option<AtspiEvent<'a>> {
    let raw_bytes = match input_entry {
        InputChannel::EventValue(raw_bytes) => raw_bytes,
        InputChannel::Loss(loss) => {
            apply(InputBatch::Loss(loss), None);
            return None;
        }
    };
    summary.incoming += 1;
    let Ok(correspondence) = raw_bytes.correspondence() else {
        summary.malformed_state += 1;
        return None;
    };
    let input_entry = if raw_bytes.rescued() {
        InputBatch::Rescue(&correspondence)
    } else {
        InputBatch::MessageText(&correspondence)
    };
    if !apply(input_entry, Some(raw_bytes.delivered_value())) {
        summary.filtered_items += 1;
        return None;
    }
    decode_event(&correspondence).ok()
}

#[cfg(test)]
mod backpressure;

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::tests_common::{input_event, owner_changed};

    const OBJECT: &str = "/org/a11y/atspi/accessible/3";
    const OTHER: &str = "/org/a11y/atspi/accessible/4";

    fn raw_bytes(bytes: &[u8]) -> EventRaw {
        EventRaw::copy_contents(bytes).unwrap()
    }

    fn current_status(file_path: &str, detail: &str, data1: i32) -> EventRaw {
        raw_bytes(&input_event(
            ["Object", "StateChanged"],
            [":1.7", file_path],
            detail,
            data1,
            None,
        ))
    }

    fn spoken_text(file_path: &str) -> EventRaw {
        raw_bytes(&input_event(
            ["Object", "TextChanged"],
            [":1.7", file_path],
            "insert",
            0,
            None,
        ))
    }

    fn types(verification_batch: &BatchEvents) -> Vec<(String, String, Priority)> {
        verification_batch
            .displayable()
            .map(|(input_event, precedence)| {
                (
                    input_event.accessible_object.path.to_owned(),
                    format!("{}:{}", input_event.value_type, input_event.detail),
                    precedence,
                )
            })
            .collect()
    }

    #[test]
    fn repeated_focus_on_same_object_is_presented_once() {
        let mut verification_batch = BatchEvents::new();
        for data1 in [1, 0, 1] {
            verification_batch
                .add_to_end(current_status(OBJECT, "focused", data1))
                .ok()
                .unwrap();
        }
        let summary = verification_batch.sort_items(|_| true);
        assert_eq!(summary.incoming, 3);
        assert_eq!(summary.voided, 2);
        assert_eq!(summary.displayable, 1);
        // The last one stays, with focus on
        let (input_event, _) = verification_batch.displayable().next().unwrap();
        assert_eq!(input_event.data1, 1);
    }

    #[test]
    fn all_changes_apply_in_arrival_order_even_if_cancelled() {
        let mut verification_batch = BatchEvents::new();
        verification_batch
            .add_to_end(current_status(OBJECT, "checked", 1))
            .ok()
            .unwrap();
        verification_batch
            .add_to_end(current_status(OBJECT, "checked", 0))
            .ok()
            .unwrap();
        let mut seen_items = Vec::new();
        verification_batch.sort_items(|input_entry| {
            let InputBatch::MessageText(correspondence) = input_entry else {
                panic!("aviso inesperado");
            };
            seen_items.push(decode_event(correspondence).unwrap().data1);
            true
        });
        assert_eq!(seen_items, [1, 0]);
    }

    #[test]
    fn presents_by_priority_then_by_arrival_order() {
        let mut verification_batch = BatchEvents::new();
        verification_batch
            .add_to_end(spoken_text(OBJECT))
            .ok()
            .unwrap();
        verification_batch
            .add_to_end(current_status(OTHER, "focused", 1))
            .ok()
            .unwrap();
        verification_batch
            .add_to_end(spoken_text(OTHER))
            .ok()
            .unwrap();
        verification_batch.sort_items(|_| true);
        let order = types(&verification_batch);
        assert_eq!(order[0].1, "StateChanged:focused");
        assert_eq!(order[0].2, Priority::Addition);
        assert_eq!(order[1].0, OBJECT);
        assert_eq!(order[2].0, OTHER);
    }

    #[test]
    fn inserted_text_is_never_cancelled() {
        let mut verification_batch = BatchEvents::new();
        verification_batch
            .add_to_end(spoken_text(OBJECT))
            .ok()
            .unwrap();
        verification_batch
            .add_to_end(spoken_text(OBJECT))
            .ok()
            .unwrap();
        let summary = verification_batch.sort_items(|_| true);
        assert_eq!(summary.voided, 0);
        assert_eq!(summary.displayable, 2);
    }

    #[test]
    fn filtered_content_is_not_presented_or_cancelled() {
        let mut verification_batch = BatchEvents::new();
        verification_batch
            .add_to_end(current_status(OBJECT, "focused", 1))
            .ok()
            .unwrap();
        verification_batch
            .add_to_end(current_status(OBJECT, "focused", 1))
            .ok()
            .unwrap();
        let mut call = 0;
        // The second one is filtered out: the first one stays.
        let summary = verification_batch.sort_items(|_| {
            call += 1;
            call == 1
        });
        assert_eq!(summary.filtered_items, 1);
        assert_eq!(summary.voided, 0);
        assert_eq!(summary.displayable, 1);
    }

    #[test]
    fn non_event_changes_are_applied_but_not_presented() {
        let mut verification_batch = BatchEvents::new();
        verification_batch
            .add_to_end(raw_bytes(&owner_changed(":1.9", ":1.9", "")))
            .ok()
            .unwrap();
        let mut applied_values = 0;
        let summary = verification_batch.sort_items(|_| {
            applied_values += 1;
            true
        });
        assert_eq!(applied_values, 1);
        assert_eq!(summary.displayable, 0);
    }

    #[test]
    fn full_batch_returns_event() {
        let mut verification_batch = BatchEvents::new();
        for _ in 0..EVENTS_PER_BATCH {
            verification_batch
                .add_to_end(spoken_text(OBJECT))
                .ok()
                .unwrap();
        }
        assert!(verification_batch.add_to_end(spoken_text(OBJECT)).is_err());
        assert_eq!(
            verification_batch.sort_items(|_| true).displayable,
            EVENTS_PER_BATCH
        );
    }

    #[test]
    fn coalesces_repeated_format_changes_for_same_object() {
        let mut verification_batch = BatchEvents::new();
        for file_path in [OBJECT, OBJECT, OTHER, OBJECT] {
            let change_event = input_event(
                ["Object", "TextAttributesChanged"],
                [":1.7", file_path],
                "",
                0,
                None,
            );
            verification_batch
                .add_to_end(raw_bytes(&change_event))
                .ok()
                .unwrap();
        }
        let summary = verification_batch.sort_items(|_| true);
        assert_eq!(summary.voided, 2);
        assert_eq!(
            types(&verification_batch),
            [
                (
                    OTHER.into(),
                    "TextAttributesChanged:".into(),
                    Priority::Normal
                ),
                (
                    OBJECT.into(),
                    "TextAttributesChanged:".into(),
                    Priority::Normal
                ),
            ]
        );
    }

    #[test]
    fn preserves_minimize_restore_order_and_groups_repeats() {
        let mut verification_batch = BatchEvents::new();
        for (file_path, value_type) in [
            (OBJECT, "Minimize"),
            (OTHER, "Minimize"),
            (OBJECT, "Minimize"),
            (OBJECT, "Restore"),
        ] {
            let change_event =
                input_event(["Window", value_type], [":1.7", file_path], "", 0, None);
            verification_batch
                .add_to_end(raw_bytes(&change_event))
                .ok()
                .unwrap();
        }
        assert_eq!(verification_batch.sort_items(|_| true).voided, 1);
        assert_eq!(
            types(&verification_batch),
            [
                (OTHER.into(), "Minimize:".into(), Priority::Maximum),
                (OBJECT.into(), "Minimize:".into(), Priority::Maximum),
                (OBJECT.into(), "Restore:".into(), Priority::Maximum),
            ]
        );
    }

    #[test]
    fn fill_drains_channel_and_replaces_previous_batch() {
        let (mut emitter, mut receiver) = crate::event_channel::create_channel_events(8).unwrap();
        let mut verification_batch = BatchEvents::new();
        verification_batch
            .add_to_end(spoken_text(OTHER))
            .ok()
            .unwrap();
        let bytes = input_event(
            ["Object", "StateChanged"],
            [":1.7", OBJECT],
            "focused",
            1,
            None,
        );
        emitter.publish_value(&MessageText::decode_message(&bytes).unwrap());
        assert_eq!(verification_batch.populate(&mut receiver), 1);
        verification_batch.sort_items(|_| true);
        assert_eq!(types(&verification_batch)[0].0, OBJECT);
    }
}
