//! Bounded loss notices, ordered relative to the message ring.

use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use concurrency::{Consumer, ErrorCreationRing, Producer, Reading, create_ring};
use infrastructure_dbus::{LONG_MAXIMUM_NAME, MessageText, validate_name_bus};

use crate::applications::{ChangeApplication, NoticeRecord, SourceChange, detect_notice};

const SLOTS_NOTIFICATIONS: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
struct NameEmitter {
    length: usize,
    bytes: [u8; LONG_MAXIMUM_NAME],
}

impl NameEmitter {
    fn of_notice(notice: Option<NoticeRecord<'_>>, message: &MessageText<'_>) -> Option<Self> {
        let object_name = match notice {
            Some(NoticeRecord::ApplicationInstance(
                ChangeApplication::New(bus) | ChangeApplication::Exited(bus),
                _,
            )) => bus.as_bytes(),
            Some(NoticeRecord::RecordAvailable) => return None,
            None => return Self::who_sent(message),
        };
        Self::of_bytes(object_name)
    }

    // The application that sent a signal, whatever it says.
    fn who_sent(message: &MessageText<'_>) -> Option<Self> {
        Self::of_bytes(message.masthead().data_fields.sender?.bytes())
    }

    fn of_bytes(object_name: &[u8]) -> Option<Self> {
        if object_name.first() != Some(&b':') || validate_name_bus(object_name).is_err() {
            return None;
        }
        let mut bytes = [0; LONG_MAXIMUM_NAME];
        bytes
            .get_mut(..object_name.len())?
            .copy_from_slice(object_name);
        Some(Self {
            length: object_name.len(),
            bytes,
        })
    }

    fn spoken_text(&self) -> Option<&str> {
        std::str::from_utf8(self.bytes.get(..self.length)?).ok()
    }
}

/// A signal did not reach the mirror. With no identifiable emitter, all applications are
/// invalidated.
#[derive(Debug)]
pub struct LossEvents {
    emitter: Option<NameEmitter>,
    /// Who said from the desktop that the application came or left. Only the registry can.
    teller: Option<NameEmitter>,
    /// The teller was not the registry, so only its own signal was lost.
    is_refuted: Cell<bool>,
    registry_restarted: bool,
}

impl LossEvents {
    /// Unique name of the affected application, if it could be kept.
    #[must_use]
    pub fn emitter(&self) -> Option<&str> {
        let teller = self.teller.as_ref().filter(|_| self.is_refuted.get());
        teller.or(self.emitter.as_ref())?.spoken_text()
    }

    /// Decides whether the one that told of the application is believed.
    pub(crate) fn judge(&self, is_believed: impl FnOnce(&str) -> bool) {
        if let Some(teller) = self.teller.as_ref().and_then(NameEmitter::spoken_text) {
            self.is_refuted.set(!is_believed(teller));
        }
    }

    /// Tells whether the registry started again, so it knows nothing of the subscriptions.
    #[must_use]
    pub const fn registry_restarted(&self) -> bool {
        self.registry_restarted
    }
}

struct Notice {
    sequence_chain: u64,
    /// Missing if the desktop told of an application by a name that cannot be kept. Then who said it
    /// decides how much was lost.
    emitter: Option<NameEmitter>,
    teller: Option<NameEmitter>,
}

// Who tells from the desktop that an application came or left, which any program can send.
fn teller_of(notice: Option<&NoticeRecord<'_>>, message: &MessageText<'_>) -> Option<NameEmitter> {
    match notice? {
        NoticeRecord::ApplicationInstance(_, SourceChange::Desktop) => {
            NameEmitter::who_sent(message)
        }
        _ => None,
    }
}

#[derive(Default)]
struct Marks {
    last_general: AtomicU64,
    last_delivered: AtomicU64,
    /// The notice of a registry that started again was lost. The next general loss tells it.
    registry_restarted: AtomicBool,
}

pub(super) struct NotificationsEmitter {
    pending_queue: Producer<Notice>,
    marks: Arc<Marks>,
    // In a gap between two messages, one pending notice per emitter is enough.
    dispatched: Vec<Notice>,
    last_general: u64,
    general_in_gap: bool,
}

impl NotificationsEmitter {
    pub(super) fn note(&mut self, sequence_chain: u64, correspondence: &MessageText<'_>) -> bool {
        let notice = detect_notice(correspondence);
        if matches!(notice, Some(NoticeRecord::RecordAvailable)) {
            self.marks.registry_restarted.store(true, Ordering::Release);
        }
        // Coalescing only covers pending notices. An RMW sees the consumer's most recent
        // acknowledgement even if it delivered the notice and queried the mirror again.
        let delivered = self.marks.last_delivered.fetch_add(0, Ordering::AcqRel);
        if self.general_in_gap && self.last_general > delivered {
            return false;
        }
        let teller = teller_of(notice.as_ref(), correspondence);
        let emitter = NameEmitter::of_notice(notice, correspondence);
        if emitter.is_some() || teller.is_some() {
            if self.dispatched.iter().any(|notice| {
                notice.sequence_chain > delivered
                    && notice.emitter == emitter
                    && notice.teller == teller
            }) {
                return false;
            }
            let notice = Notice {
                sequence_chain,
                emitter: emitter.clone(),
                teller: teller.clone(),
            };
            if self.pending_queue.transmit_message(notice).is_ok() {
                if self.dispatched.len() == SLOTS_NOTIFICATIONS {
                    self.dispatched
                        .retain(|notice| notice.sequence_chain > delivered);
                }
                if self.dispatched.len() < SLOTS_NOTIFICATIONS {
                    self.dispatched.push(Notice {
                        sequence_chain,
                        emitter,
                        teller,
                    });
                }
                return true;
            }
        }
        self.last_general = sequence_chain;
        self.general_in_gap = true;
        self.dispatched.clear();
        self.marks
            .last_general
            .store(sequence_chain, Ordering::Release);
        true
    }

    pub(super) const fn last_general(&self) -> u64 {
        self.last_general
    }

    pub(super) fn published(&mut self) {
        self.general_in_gap = false;
        self.dispatched.clear();
    }
}

pub(super) struct NotificationsReceiver {
    pending_queue: Consumer<Notice>,
    marks: Arc<Marks>,
    pending: Option<Notice>,
    general_delivered: u64,
}

impl NotificationsReceiver {
    pub(super) fn observe(&mut self) -> u64 {
        self.prepare();
        let general = self.marks.last_general.load(Ordering::Acquire);
        if general > self.general_delivered {
            // A precise notice earlier than the general mark is already published.
            self.prepare();
        }
        general
    }

    fn prepare(&mut self) {
        if self.pending.is_none()
            && let Reading::Element(notice) = self.pending_queue.receive()
        {
            self.pending = Some(notice);
        }
    }

    pub(super) fn following(&mut self, general: u64, upper_bound: u64) -> Option<LossEvents> {
        let general =
            (general > self.general_delivered && general <= upper_bound).then_some(general);
        if let Some(notice) = &self.pending
            && general.map_or(notice.sequence_chain <= upper_bound, |general| {
                notice.sequence_chain < general
            })
        {
            let notice = self.pending.take()?;
            self.deliver(notice.sequence_chain);
            return Some(LossEvents {
                emitter: notice.emitter,
                teller: notice.teller,
                is_refuted: Cell::new(false),
                registry_restarted: false,
            });
        }
        let sequence_chain = general?;
        self.general_delivered = sequence_chain;
        self.deliver(sequence_chain);
        // Taken after the delivery, so a restart that joined this loss is not left behind.
        let restarted = &self.marks.registry_restarted;
        Some(LossEvents {
            emitter: None,
            teller: None,
            is_refuted: Cell::new(false),
            registry_restarted: restarted.swap(false, Ordering::AcqRel),
        })
    }

    fn deliver(&self, sequence_chain: u64) {
        self.marks
            .last_delivered
            .fetch_max(sequence_chain, Ordering::AcqRel);
    }
}

pub(super) fn create_notifications()
-> Result<(NotificationsEmitter, NotificationsReceiver), ErrorCreationRing> {
    let (producer, consumer) = create_ring(SLOTS_NOTIFICATIONS)?;
    let marks = Arc::new(Marks::default());
    let mut dispatched = Vec::new();
    dispatched
        .try_reserve_exact(SLOTS_NOTIFICATIONS)
        .map_err(|_| ErrorCreationRing::ReserveFailed)?;
    Ok((
        NotificationsEmitter {
            pending_queue: producer,
            marks: Arc::clone(&marks),
            dispatched,
            last_general: 0,
            general_in_gap: false,
        },
        NotificationsReceiver {
            pending_queue: consumer,
            marks,
            pending: None,
            general_delivered: 0,
        },
    ))
}
