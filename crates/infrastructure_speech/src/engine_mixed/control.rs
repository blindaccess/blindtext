//! Cuts the work of every engine from the input thread.

use std::sync::Arc;

use concurrency::{CounterGeneration, MarkGeneration};

use crate::{ControlPiper, ControlSpeech, ErrorControlSpeech};

/// Invalidates the pending orders and the synthesis of every engine.
#[derive(Clone)]
pub struct ControlMixed {
    espeak: ControlSpeech,
    piper: ControlPiper,
    navigation: Option<ControlPiper>,
    generations: Arc<CounterGeneration>,
}

impl ControlMixed {
    pub(super) fn new_item(
        espeak: ControlSpeech,
        piper: ControlPiper,
        navigation: Option<ControlPiper>,
    ) -> Self {
        Self {
            espeak,
            piper,
            navigation,
            generations: Arc::new(CounterGeneration::new_item()),
        }
    }

    pub(super) fn current_item(&self) -> MarkGeneration {
        self.generations.current_item()
    }

    /// Cuts every engine and invalidates the orders not dispatched yet.
    ///
    /// # Errors
    /// An engine ended or the generations ran out.
    pub fn cut_off(&self) -> Result<(), ErrorControlSpeech> {
        let espeak = self.espeak.cut_off();
        let navigation = self.navigation.as_ref().map_or(Ok(()), cut_piper);
        let piper = cut_piper(&self.piper);
        let advance = self
            .generations
            .move_ahead()
            .ok_or(ErrorControlSpeech::GenerationExhausted);
        espeak.and(navigation).and(piper).and(advance.map(|_| ()))
    }
}

fn cut_piper(control: &ControlPiper) -> Result<(), ErrorControlSpeech> {
    control
        .cut_off()
        .map_err(|_| ErrorControlSpeech::ClosedItem)
}
