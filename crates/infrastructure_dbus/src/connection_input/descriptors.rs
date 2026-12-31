//! The descriptors that came and that no message has claimed yet.

use std::os::fd::OwnedFd;

use ffi_linux::MAX_DESCRIPTORS_RECEIVED;

use super::ErrorInput;

/// Losses that can wait for their messages. The loop never has more than one at a time.
const LOSSES: usize = 16;

/// The losses that wait, in their order. Each one keeps how many descriptors came between the loss before
/// it and itself: they belong to messages earlier than the one that lost them, and those messages claim
/// them first.
#[derive(Default)]
struct Losses {
    before: [usize; LOSSES],
    count: usize,
}

impl Losses {
    /// Notes a loss that came with these descriptors in the queue.
    fn add(&mut self, queued: usize) {
        let known: usize = self.before.iter().sum();
        if let Some(before) = self.before.get_mut(self.count) {
            *before = queued.saturating_sub(known);
            self.count = self.count.saturating_add(1);
        }
    }

    /// The descriptors before the first loss, if there is any.
    fn first(&mut self) -> Option<&mut usize> {
        self.before.first_mut().filter(|_| self.count > 0)
    }

    /// Leaves the first loss, whose message is known.
    fn forget_first(&mut self) {
        self.before[0] = 0;
        self.before.rotate_left(1);
        self.count = self.count.saturating_sub(1);
    }
}

/// Fixed queue of received descriptors that no message has claimed yet.
pub(super) struct QueueDescriptors {
    /// The first `quantity` are `Some`, in arrival order; the rest are `None`.
    pub(super) slots: [Option<OwnedFd>; MAX_DESCRIPTORS_RECEIVED],
    quantity: usize,
    /// Reads that closed descriptors and have not yet been attributed to a message.
    losses: Losses,
}

impl QueueDescriptors {
    pub(super) fn new() -> Self {
        Self {
            slots: std::array::from_fn(|_| None),
            quantity: 0,
            losses: Losses::default(),
        }
    }

    /// Takes out the oldest descriptor. Whoever receives it owns it.
    fn remove_first(&mut self) -> Option<OwnedFd> {
        let first_element = self.slots.first_mut()?.take()?;
        self.slots.rotate_left(1);
        self.quantity = self.quantity.saturating_sub(1);
        Some(first_element)
    }

    pub(super) fn register_entry(&mut self, incoming: usize, lost_items: bool) {
        if lost_items {
            self.losses.add(self.quantity);
        } else {
            self.quantity = self.quantity.saturating_add(incoming);
        }
    }

    /// Whether another loss could be told from the ones that wait.
    pub(super) const fn has_room_for_loss(&self) -> bool {
        self.losses.count < LOSSES
    }

    /// Delivers to `output_result` the descriptors the message declares, or says why it cannot.
    pub(super) fn claim(
        &mut self,
        declared: u32,
        negotiated: bool,
        output_result: &mut [Option<OwnedFd>],
    ) -> Result<(), ErrorInput> {
        if declared == 0 {
            return Ok(());
        }
        if !negotiated {
            return Err(ErrorInput::DescriptorsWithoutNegotiate { declared });
        }
        let how_many = usize::try_from(declared).unwrap_or(usize::MAX);
        let before = self.losses.first().copied();
        if let Some(before) = before.filter(|before| how_many > *before) {
            self.losses.forget_first();
            // This message owns the loss: the earlier ones were left over.
            for _ in 0..before {
                drop(self.remove_first());
            }
            return Err(ErrorInput::DescriptorsLost);
        }
        if how_many > self.quantity {
            return Err(ErrorInput::DescriptorsMissing {
                declared,
                incoming: self.quantity,
            });
        }
        let available_items = output_result
            .iter()
            .filter(|slot_index| slot_index.is_none())
            .count();
        if how_many > available_items {
            return Err(ErrorInput::OutputInsufficient {
                declared,
                available_items,
            });
        }
        for slot_index in output_result
            .iter_mut()
            .filter(|slot_index| slot_index.is_none())
            .take(how_many)
        {
            *slot_index = self.remove_first();
        }
        if let Some(before) = self.losses.first() {
            *before = before.saturating_sub(how_many);
        }
        Ok(())
    }

    /// Takes the descriptors of a message that is left out, and closes them.
    pub(super) fn drop_claimed(
        &mut self,
        declared: u32,
        negotiated: bool,
    ) -> Result<(), ErrorInput> {
        let mut unused: [Option<OwnedFd>; MAX_DESCRIPTORS_RECEIVED] = std::array::from_fn(|_| None);
        match self.claim(declared, negotiated, &mut unused) {
            Ok(()) | Err(ErrorInput::DescriptorsLost) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// With an empty reception there cannot be descriptors without an owner: every message that
    /// carried them has already been delivered.
    pub(super) fn require_without_leftovers(&self, bytes_pending: usize) -> Result<(), ErrorInput> {
        if bytes_pending == 0 && (self.quantity > 0 || self.losses.count > 0) {
            return Err(ErrorInput::DescriptorsLeftovers {
                remaining_excess: self.quantity.saturating_add(self.losses.count),
            });
        }
        Ok(())
    }
}
