//! Passes events from the loop thread to the thread that consumes them, without allocating memory.
//!
//! The loop calls [`EmitterEvents::publish_value`] for each signal, on its own thread and without
//! being able to block. The emitter keeps only the event signals, the cache ones (`AddAccessible`,
//! `RemoveAccessible`, `Ready`), `Socket.Available`, which announces a new application, and
//! `NameOwnerChanged`, which says when an application goes away; it copies them into a fixed slot
//! of the ring and wakes the consumer. For a change whose text does not fit, both of its ends are
//! passed. If the ring is full or another event does not fit, it counts it as discarded and reports
//! which mirror was left out of date. The notices use their own ring so as not to occupy the slots
//! reserved for focus and the lifecycle.

mod losses;
mod raw_bytes;
mod rescue_event;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::{self, Thread};
use std::time::Instant;

use concurrency::{Consumer, ErrorCreationRing, ErrorSending, Producer, Reading, create_ring};
use infrastructure_dbus::MessageText;

use self::losses::{NotificationsEmitter, NotificationsReceiver, create_notifications};
use self::rescue_event::{EmitterRescue, ReceiverRescue, ResultRescue, create_rescue};
use crate::applications::detect_notice;
use crate::event_discard::{KeyEvent, Priority, precedence};
use crate::input_event::{PREFIX_INTERFACE_EVENT, REGISTRY_KEYBOARD, decode_event};

/// Interface of the AT-SPI cache signals.
const INTERFACE_CACHE: &[u8] = b"org.a11y.atspi.Cache";
/// Interface and member of the signal that reports when a name changes owner.
const INTERFACE_BUS: &[u8] = b"org.freedesktop.DBus";
const MEMBER_CHANGE_OWNER: &[u8] = b"NameOwnerChanged";
/// Interface and member of the signal with which a new application announces that it is available.
const INTERFACE_SOCKET: &[u8] = b"org.a11y.atspi.Socket";
const MEMBER_AVAILABLE: &[u8] = b"Available";

/// `true` if the signal is useful to the consumer: AT-SPI event, cache signal, available
/// application or owner change.
fn matters(correspondence: &MessageText<'_>) -> bool {
    let data_fields = &correspondence.masthead().data_fields;
    let Some(interface) = data_fields.interface else {
        return false;
    };
    let interface = interface.bytes();
    let member = data_fields
        .member
        .map(infrastructure_dbus::StringValue::bytes);
    let event_util = match interface {
        b"org.a11y.atspi.Event.Window" => {
            !matches!(member, Some(b"DesktopCreate" | b"DesktopDestroy"))
        }
        another_item if another_item == REGISTRY_KEYBOARD.as_bytes() => {
            member == Some(b"Modifiers")
        }
        another_item => another_item.starts_with(PREFIX_INTERFACE_EVENT.as_bytes()),
    };
    event_util
        || interface == INTERFACE_CACHE
        || (interface == INTERFACE_BUS && member == Some(MEMBER_CHANGE_OWNER))
        || (interface == INTERFACE_SOCKET && member == Some(MEMBER_AVAILABLE))
}

struct Publication {
    sequence_chain: u64,
    loss_general: u64,
    input_event: EventRaw,
}

#[allow(clippy::large_enum_variant)] // both variants travel without reserving memory
pub(crate) enum InputChannel {
    EventValue(EventRaw),
    Loss(LossEvents),
}

impl InputChannel {
    pub(crate) const fn input_event(&self) -> Option<&EventRaw> {
        match self {
            Self::EventValue(input_event) => Some(input_event),
            Self::Loss(_) => None,
        }
    }
}

pub use losses::LossEvents;
pub use raw_bytes::{BYTES_SLOT_EVENT, EventRaw};

/// Counters shared between the two ends.
#[derive(Default)]
struct Counters {
    incoming: AtomicU64,
    discarded_items: AtomicU64,
}

// The emitter's fields are destroyed in order. When this guard drops, the producer has already
// published the close, and any pending notice is already visible to the receiver.
struct WakeToTheClose(Thread);

impl Drop for WakeToTheClose {
    fn drop(&mut self) {
        self.0.unpark();
    }
}

/// End of the loop. It is not safe to let it block: `publish_value` waits for nothing.
pub struct EmitterEvents {
    producer: Producer<Publication>,
    alerts: NotificationsEmitter,
    rescue_event: EmitterRescue,
    threshold_under: usize,
    threshold_normal: usize,
    threshold_protected: usize,
    counters: Arc<Counters>,
    consumer: WakeToTheClose,
}

impl EmitterEvents {
    /// Looks at a signal and, if it is useful to the consumer, passes it on. The others are
    /// ignored.
    pub fn publish_value(&mut self, correspondence: &MessageText<'_>) {
        if !matters(correspondence) {
            return;
        }
        let sequence_chain = self.counters.incoming.fetch_add(1, Ordering::Relaxed) + 1;
        if !self.admit(correspondence) {
            self.discard_item(sequence_chain, correspondence);
            return;
        }
        let Some(input_event) = EventRaw::copy_contents(correspondence.bytes())
            .or_else(|| EventRaw::shorten_change(correspondence))
        else {
            self.trim_or_discard(sequence_chain, correspondence);
            return;
        };
        let publishing = Publication {
            sequence_chain,
            loss_general: self.alerts.last_general(),
            input_event,
        };
        match self.producer.transmit_message(publishing) {
            Ok(()) => self.wake_per_publication(),
            Err(ErrorSending::Filled(publishing)) if is_focus_recoverable(correspondence) => {
                self.rescue_data(publishing, correspondence);
            }
            Err(_) => self.discard_item(sequence_chain, correspondence),
        }
    }

    fn trim_or_discard(&mut self, sequence_chain: u64, correspondence: &MessageText<'_>) {
        let Some(input_event) = EventRaw::summarize_focus(correspondence) else {
            self.discard_item(sequence_chain, correspondence);
            return;
        };
        self.rescue_data(
            Publication {
                sequence_chain,
                loss_general: 0,
                input_event,
            },
            correspondence,
        );
    }

    fn discard_item(&mut self, sequence_chain: u64, correspondence: &MessageText<'_>) {
        self.counters
            .discarded_items
            .fetch_add(1, Ordering::Relaxed);
        if self.alerts.note(sequence_chain, correspondence) {
            self.consumer.0.unpark();
        }
    }

    fn wake_per_publication(&mut self) {
        self.alerts.published();
        self.consumer.0.unpark();
    }

    fn rescue_data(&mut self, mut publishing: Publication, correspondence: &MessageText<'_>) {
        let notice = self.alerts.note(publishing.sequence_chain, correspondence);
        publishing.input_event.mark_rescued();
        publishing.loss_general = self.alerts.last_general();
        let outcome = self.rescue_event.publish_value(publishing);
        if outcome != ResultRescue::Saved {
            self.counters
                .discarded_items
                .fetch_add(1, Ordering::Relaxed);
        }
        if notice || outcome != ResultRescue::Denied {
            self.consumer.0.unpark();
        }
    }

    fn admit(&self, correspondence: &MessageText<'_>) -> bool {
        let occupancy = self.producer.occupancy();
        if occupancy < self.threshold_under {
            return true;
        }
        let has_reserve_protected = occupancy < self.threshold_protected;
        let Ok(input_event) = decode_event(correspondence) else {
            // The cache, registry and bus lifecycle signals also use the reserved slots.
            return has_reserve_protected
                && !correspondence
                    .masthead()
                    .data_fields
                    .interface
                    .is_some_and(|interface| {
                        interface
                            .bytes()
                            .starts_with(PREFIX_INTERFACE_EVENT.as_bytes())
                    });
        };
        if matches!(
            (
                input_event.class_kind,
                input_event.value_type,
                input_event.detail
            ),
            ("Focus", _, _)
                | ("Object", "StateChanged", "focused")
                | ("Object", "ActiveDescendantChanged", _)
        ) {
            return true;
        }
        // Nothing else brings back what has just appeared, which may be a notice.
        if input_event.detail == "showing" && input_event.data1 != 0 {
            return has_reserve_protected;
        }
        match precedence(&KeyEvent::from(&input_event)) {
            Priority::Removal | Priority::MoreRemoval => {
                has_reserve_protected && detect_notice(correspondence).is_some()
            }
            Priority::Addition | Priority::MoreAddition | Priority::Maximum => {
                has_reserve_protected
            }
            _ => occupancy < self.threshold_normal,
        }
    }
}

fn is_focus_recoverable(correspondence: &MessageText<'_>) -> bool {
    decode_event(correspondence).is_ok_and(|input_event| input_event.is_gain_of_focus())
}

/// Consumer end. It is created on that thread: it is the one `publish_value` wakes.
pub struct ReceiverEvents {
    consumer: Consumer<Publication>,
    pending: Option<Publication>,
    rescue_event: ReceiverRescue,
    rescued_focus: Option<Publication>,
    alerts: NotificationsReceiver,
    counters: Arc<Counters>,
    /// The emitter is gone (the loop ended) and nothing is left to read.
    disconnected: bool,
}

impl ReceiverEvents {
    /// The next message. Loss notices are consumed here without modifying a mirror.
    pub fn receive(&mut self) -> Option<EventRaw> {
        while let Some(input_entry) = self.following() {
            if let InputChannel::EventValue(input_event) = input_entry {
                return Some(input_event);
            }
        }
        None
    }

    pub(crate) fn following(&mut self) -> Option<InputChannel> {
        // When the ring is seen empty, only the notices and rescues observed earlier are delivered.
        let mut general = self.alerts.observe();
        self.observe_rescue();
        let closed_item = self.read_ring();
        if self.pending.is_some() || self.rescued_focus.is_some() || closed_item {
            // Acquiring a publication or the close makes the earlier writes visible.
            self.observe_rescue();
            general = self.alerts.observe();
        }
        let choose_rescue = self
            .rescued_focus
            .as_ref()
            .is_some_and(|navigation_target| {
                self.pending
                    .as_ref()
                    .is_none_or(|normal| navigation_target.sequence_chain < normal.sequence_chain)
            });
        let upcoming_item = if choose_rescue {
            &mut self.rescued_focus
        } else {
            &mut self.pending
        };
        if let Some(publishing) = upcoming_item.as_ref() {
            // A rescue and its notice share a sequence. The notice is applied first.
            general = publishing.loss_general;
        }
        let upper_bound = upcoming_item
            .as_ref()
            .map_or(u64::MAX, |p| p.sequence_chain);
        if let Some(loss) = self.alerts.following(general, upper_bound) {
            return Some(InputChannel::Loss(loss));
        }
        let input_event = upcoming_item
            .take()
            .map(|p| InputChannel::EventValue(p.input_event));
        self.disconnected |= closed_item && input_event.is_none();
        input_event
    }

    fn observe_rescue(&mut self) {
        if self.rescued_focus.is_none() {
            self.rescued_focus = self.rescue_event.record();
        }
    }

    fn read_ring(&mut self) -> bool {
        if self.pending.is_some() {
            return false;
        }
        match self.consumer.receive() {
            Reading::Element(publishing) => self.pending = Some(publishing),
            Reading::Blank => {}
            Reading::Disconnected => return true,
        }
        false
    }

    /// `true` when the loop that fed the channel has ended and everything it left has been read. It
    /// only learns this when calling [`receive`](Self::receive) with the ring empty; it consumes
    /// nothing.
    #[must_use]
    pub const fn disconnected(&self) -> bool {
        self.disconnected
    }

    /// Sleeps until an event arrives or `upper_bound` expires. It may return earlier, without events.
    pub fn wait_until_ready(&self, upper_bound: Instant) {
        let currently = Instant::now();
        if let Some(wait_period) = upper_bound.checked_duration_since(currently) {
            thread::park_timeout(wait_period);
        }
    }

    /// Events the emitter saw, including the discarded ones.
    #[must_use]
    pub fn incoming(&self) -> u64 {
        self.counters.incoming.load(Ordering::Relaxed)
    }

    /// Events lost due to a full ring or because they did not fit in the slot.
    #[must_use]
    pub fn discarded_items(&self) -> u64 {
        self.counters.discarded_items.load(Ordering::Relaxed)
    }
}

/// Creates the channel with `buffer_capacity` slots. The receiver is bound to the thread that creates it.
///
/// # Errors
/// Zero or excessive capacity, or not enough memory for the ring.
pub fn create_channel_events(
    buffer_capacity: usize,
) -> Result<(EmitterEvents, ReceiverEvents), ErrorCreationRing> {
    create_channel_for(buffer_capacity, thread::current())
}

/// Creates the channel for a receiver that will be used by another thread, the one to wake.
pub(crate) fn create_channel_for(
    buffer_capacity: usize,
    receiving: Thread,
) -> Result<(EmitterEvents, ReceiverEvents), ErrorCreationRing> {
    let (producer, consumer) = create_ring(buffer_capacity)?;
    let (notifications_emitter, notifications_receiver) = create_notifications()?;
    let (rescue_emitter, rescue_receiver) = create_rescue();
    let counters = Arc::new(Counters::default());
    let reserve_removal = (buffer_capacity / 32).max(2).min(buffer_capacity - 1);
    let reserve_normal = (buffer_capacity / 64).max(1).min(reserve_removal);
    let reserve_protected = (buffer_capacity / 128).max(1).min(reserve_normal);
    Ok((
        EmitterEvents {
            producer,
            alerts: notifications_emitter,
            rescue_event: rescue_emitter,
            threshold_under: buffer_capacity - reserve_removal,
            threshold_normal: buffer_capacity - reserve_normal,
            threshold_protected: buffer_capacity - reserve_protected,
            counters: Arc::clone(&counters),
            consumer: WakeToTheClose(receiving),
        },
        ReceiverEvents {
            consumer,
            pending: None,
            rescue_event: rescue_receiver,
            rescued_focus: None,
            alerts: notifications_receiver,
            counters,
            disconnected: false,
        },
    ))
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::tests_common::{input_event, socket_available};

    #[test]
    fn desktop_notifications_do_not_enter_window_event_channel() {
        let (mut emitter, mut receiver) = create_channel_events(4).unwrap();
        for member in ["DesktopCreate", "DesktopDestroy"] {
            let bytes = input_event(["Window", member], [":1.9", "/objeto"], "", 0, None);
            let correspondence = MessageText::decode_message(&bytes).unwrap();
            for _ in 0..100 {
                emitter.publish_value(&correspondence);
            }
        }
        let bytes = input_event(["Window", "Minimize"], [":1.9", "/objeto"], "", 0, None);
        emitter.publish_value(&MessageText::decode_message(&bytes).unwrap());
        assert_eq!((receiver.incoming(), receiver.discarded_items()), (1, 0));
        assert_eq!(receiver.receive().unwrap().bytes(), bytes.as_slice());
        assert!(receiver.receive().is_none());
    }

    #[test]
    fn socket_available_is_published_and_received() {
        let (mut emitter, mut receiver) = create_channel_events(4).unwrap();
        let bytes = socket_available(":1.9", ":1.9");
        emitter.publish_value(&MessageText::decode_message(&bytes).unwrap());
        assert_eq!(receiver.incoming(), 1);
        assert_eq!(receiver.discarded_items(), 0);
        let raw_bytes = receiver.receive().unwrap();
        assert_eq!(raw_bytes.bytes(), bytes.as_slice());
        assert!(raw_bytes.correspondence().is_ok());
        assert!(receiver.receive().is_none());
    }

    #[test]
    fn receiver_detects_sender_exit_after_drain() {
        let (mut emitter, mut receiver) = create_channel_events(4).unwrap();
        let bytes = socket_available(":1.9", ":1.9");
        emitter.publish_value(&MessageText::decode_message(&bytes).unwrap());
        drop(emitter);
        // One event remains: it is not disconnected yet
        assert!(receiver.receive().is_some());
        assert!(!receiver.disconnected());
        assert!(receiver.receive().is_none());
        assert!(receiver.disconnected());
    }
}
