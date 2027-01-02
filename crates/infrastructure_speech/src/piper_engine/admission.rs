//! How a text becomes an order for the worker.

use std::sync::atomic::Ordering;
use std::time::Instant;

use concurrency::ErrorSending;
use domain::{KeyClipCharacter, Priority};

use super::control::drop_hint;
use super::{ErrorPiperEngine, IPA_MAX, ModeInput, Order, Piper, TEXT_MAX};
use crate::text_controls::blank_controls;

// Copy the text of an order; the controls of a normal text are not spoken.
fn fill_text(
    order: &mut Order,
    bytes: &[u8],
    operation_mode: ModeInput,
) -> Result<(), ErrorPiperEngine> {
    let destination = order
        .text
        .get_mut(..bytes.len())
        .ok_or(ErrorPiperEngine::TextContent)?;
    destination.copy_from_slice(bytes);
    if operation_mode == ModeInput::TextContent {
        blank_controls(destination);
    }
    order.length = bytes.len();
    Ok(())
}

impl Piper {
    pub(super) fn validate_input(
        &self,
        operation_mode: ModeInput,
        bytes: &[u8],
    ) -> Result<(), ErrorPiperEngine> {
        if self.operation_mode != operation_mode {
            return Err(ErrorPiperEngine::ModeIncompatible);
        }
        let upper_bound = match operation_mode {
            ModeInput::TextContent => TEXT_MAX,
            ModeInput::IpaAdapted => IPA_MAX,
        };
        if bytes.len() > upper_bound || bytes.contains(&0) {
            return Err(ErrorPiperEngine::TextContent);
        }
        Ok(())
    }

    // An order that only wants a free voice does not wait, and what was accepted is not lost for
    // one that has no room yet.
    fn check_turn(&self, precedence: Priority) -> Result<(), ErrorPiperEngine> {
        if precedence == Priority::Removal && !self.without_activity() {
            return Err(ErrorPiperEngine::Busy);
        }
        if !self.orders.has_room() && !self.orders.consumer_closed() {
            return Err(ErrorPiperEngine::QueueFull);
        }
        // the phrases that wait stay as they are
        if precedence == Priority::Replace && !self.pcm.has_room_for_notice() {
            return Err(ErrorPiperEngine::QueueFull);
        }
        Ok(())
    }

    pub(super) fn admit(
        &mut self,
        text: &str,
        precedence: Priority,
        clip: Option<KeyClipCharacter>,
        operation_mode: ModeInput,
    ) -> Result<(), ErrorPiperEngine> {
        let bytes = text.as_bytes();
        self.validate_input(operation_mode, bytes)?;
        let id = self
            .last_entry
            .checked_add(1)
            .ok_or(ErrorPiperEngine::IdentifiersExhausted)?;
        self.check_turn(precedence)?;
        // Interrupting is the cut of `say`: what came before stops being heard immediately.
        if precedence == Priority::Interrupt {
            self.cut_audio();
        }
        // A cut through the control (the key) may have advanced the generation: the old is
        // discarded now, before the worker writes the new phrase, so that its beginning is not
        // discarded later.
        let current = self.generations.current();
        if current != self.mark_audio {
            self.mark_audio = current;
            self.discard_obsolete();
        }
        // The order and the cleanup must observe the same generation.
        let mut order = Order {
            clip,
            ..Order::blank(id, current)
        };
        fill_text(&mut order, bytes, operation_mode)?;
        self.send(&order)?;
        if precedence == Priority::Replace {
            self.replace_waiting(id);
        }
        Ok(())
    }

    // Hand an order to the worker and wake it.
    fn send(&mut self, order: &Order) -> Result<(), ErrorPiperEngine> {
        // Real work goes first, even if this order only waits its turn.
        drop_hint(&self.hints, &self.canceller);
        if self.processed_item.load(Ordering::Acquire) >= self.last_entry {
            self.progress.start(Instant::now());
        }
        self.orders
            .transmit_message(*order)
            .map_err(|error| match error {
                ErrorSending::Filled(_) => ErrorPiperEngine::QueueFull,
                ErrorSending::ConsumerClosed(_) => ErrorPiperEngine::WorkerGone,
            })?;
        if order.mark != self.last_mark {
            self.first_entry = order.id;
        }
        self.last_entry = order.id;
        self.last_mark = order.mark;
        if let Some(threadlet) = self.threadlet.as_ref() {
            threadlet.unpark();
        }
        Ok(())
    }
}
