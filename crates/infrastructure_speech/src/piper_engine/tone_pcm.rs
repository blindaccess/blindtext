//! Per-order mono PCM adapter. The DSP is built before serving orders.
//!
//! The caller keeps the mark and ID in `Publicador` and checks validity on each call; it never
//! reuses a publisher from another order. The total input of an order must be a multiple of 256, as
//! in the project's PCM transport.

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite;

use ffi_rubberband::{AvailableItems, EngineRubberband, ErrorRubberband};

const BLOCK: usize = ffi_rubberband::MAXIMUM_BLOCK;
/// Rubber Band takes one step per call, of 42 samples or more. Longer calls would wait inside.
const SLICE: usize = 32;
/// Blocks of silence that measure the retained audio. A longer trial finds less than one more.
const TRIAL: usize = 128;

/// Safe wrapper, already configured for real time: mono with the configured tone and duration.
pub(super) trait DspTone {
    type Error;
    fn reset(&mut self);
    fn padding_initial(&self) -> usize;
    fn initial_lag(&self) -> usize;
    /// `entrada.len() <= 256`; an empty input with `final_` ends the stream.
    fn execute_processing(&mut self, input_entry: &[f32], final_: bool) -> Result<(), Self::Error>;
    fn available_item(&self) -> AvailableItems;
    fn retrieve(&mut self, output_result: &mut [f32]) -> usize;
}

pub(super) trait Publisher {
    fn current_state(&mut self) -> bool;
    /// Must block on backpressure and return false on cut or close.
    fn publish_value(&mut self, frame_state: &[f32; BLOCK]) -> bool;
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ErrorTone<E> {
    #[error("piper_tono.dsp")]
    Dsp(#[source] E),
    #[error("piper_tono.cortado")]
    Cut,
    #[error("piper_tono.estado")]
    State,
    #[error("piper_tono.desbordamiento")]
    Overflow,
    #[error("piper_tono.entrada_incompleta")]
    InputIncomplete,
    #[error("piper_tono.salida_insuficiente")]
    OutputInsufficient,
    #[error("piper_tono.contrato_dsp")]
    ContractDsp,
}

/// Counts the audio of the trial.
struct Counter(usize);

impl Publisher for Counter {
    fn current_state(&mut self) -> bool {
        true
    }

    fn publish_value(&mut self, frame_state: &[f32; BLOCK]) -> bool {
        self.0 += frame_state.len();
        true
    }
}

pub(super) struct TonePcm<D> {
    dsp: D,
    active_states: bool,
    input_entry: usize,
    percentage_duration: u8,
    restored_items: usize,
    discard_item: usize,
    frame_state: [f32; BLOCK],
    used: usize,
}

impl<D: DspTone> TonePcm<D> {
    pub fn new_item(dsp: D, percentage_duration: u8) -> Self {
        debug_assert!((55..=150).contains(&percentage_duration));
        Self {
            dsp,
            active_states: false,
            input_entry: 0,
            percentage_duration,
            restored_items: 0,
            discard_item: 0,
            frame_state: [0.0; BLOCK],
            used: 0,
        }
    }

    /// Tries some silence and returns the most samples that wait inside for the next ones.
    pub fn measure_held(&mut self) -> Result<usize, ErrorTone<D::Error>> {
        let (mut heard, mut held) = (Counter(0), 0);
        self.launch(&mut heard)?;
        for blocks in 1..=TRIAL {
            self.feed_input(&[0.0; BLOCK], &mut heard)?;
            let complete = blocks * BLOCK * usize::from(self.percentage_duration) / 100;
            held = held.max(complete.saturating_sub(heard.0));
        }
        self.cancel();
        Ok(held)
    }

    /// Starts a new order; `reset` discards even the pending output of the previous one.
    pub fn launch(&mut self, destination: &mut impl Publisher) -> Result<(), ErrorTone<D::Error>> {
        self.dsp.reset();
        self.active_states = true;
        self.input_entry = 0;
        self.restored_items = 0;
        self.used = 0;
        self.discard_item = self.dsp.initial_lag();
        let mut pad = self.dsp.padding_initial();
        let zero_values = [0.0; BLOCK];
        while pad > 0 {
            if !destination.current_state() {
                return self.cut_off();
            }
            let n = pad.min(BLOCK);
            self.process(&zero_values[..n], destination)?;
            pad -= n;
        }
        Ok(())
    }

    pub fn feed_input(
        &mut self,
        samples: &[f32],
        destination: &mut impl Publisher,
    ) -> Result<(), ErrorTone<D::Error>> {
        if !self.active_states {
            return Err(ErrorTone::State);
        }
        for block_segment in samples.chunks(BLOCK) {
            if !destination.current_state() {
                return self.cut_off();
            }
            self.input_entry = self
                .input_entry
                .checked_add(block_segment.len())
                .ok_or(ErrorTone::Overflow)?;
            self.process(block_segment, destination)?;
        }
        Ok(())
    }

    // Gives the engine small slices and takes what each one completes.
    fn process(
        &mut self,
        samples: &[f32],
        destination: &mut impl Publisher,
    ) -> Result<(), ErrorTone<D::Error>> {
        for slice in samples.chunks(SLICE) {
            self.dsp
                .execute_processing(slice, false)
                .map_err(ErrorTone::Dsp)?;
            self.drain_contents(destination)?;
        }
        Ok(())
    }

    /// Lets the filter's tail out without extending the order's duration.
    pub fn finalize(
        &mut self,
        destination: &mut impl Publisher,
    ) -> Result<(), ErrorTone<D::Error>> {
        if !self.active_states {
            return Err(ErrorTone::State);
        }
        if !self.input_entry.is_multiple_of(BLOCK) {
            self.active_states = false;
            return Err(ErrorTone::InputIncomplete);
        }
        if !destination.current_state() {
            return self.cut_off();
        }
        let goal = self.goal_final()?;
        if self.restored_items > goal {
            self.restored_items = goal;
            self.used = 0;
        }
        self.clear_out(destination, goal)?;
        self.active_states = false;
        if self.restored_items != goal || self.used != 0 {
            return Err(ErrorTone::OutputInsufficient);
        }
        Ok(())
    }

    fn clear_out(
        &mut self,
        destination: &mut impl Publisher,
        goal: usize,
    ) -> Result<(), ErrorTone<D::Error>> {
        // R2's resampler may retain samples when the pitch is lowered. The same input margin lets
        // its tail out. It does not count as audio of the order.
        let zero_values = [0.0; BLOCK];
        let mut margin = self.dsp.padding_initial();
        while margin > BLOCK && self.restored_items < goal {
            self.dsp
                .execute_processing(&zero_values, false)
                .map_err(ErrorTone::Dsp)?;
            self.drain_until(destination, false, goal)?;
            margin -= BLOCK;
        }
        if self.restored_items == goal {
            return Ok(());
        }
        self.dsp
            .execute_processing(&zero_values[..margin], true)
            .map_err(ErrorTone::Dsp)?;
        self.drain_until(destination, true, goal)
    }

    pub fn cancel(&mut self) {
        self.dsp.reset();
        self.active_states = false;
        self.used = 0;
    }

    fn cut_off<T>(&mut self) -> Result<T, ErrorTone<D::Error>> {
        self.cancel();
        Err(ErrorTone::Cut)
    }

    fn drain_contents(
        &mut self,
        destination: &mut impl Publisher,
    ) -> Result<(), ErrorTone<D::Error>> {
        let upper_bound = self
            .input_entry
            .checked_mul(usize::from(self.percentage_duration))
            .ok_or(ErrorTone::Overflow)?
            / 100;
        self.drain_until(destination, false, upper_bound)
    }

    fn goal_final(&self) -> Result<usize, ErrorTone<D::Error>> {
        if self.input_entry == 0 {
            return Ok(0);
        }
        let scaled = self
            .input_entry
            .checked_mul(usize::from(self.percentage_duration))
            .ok_or(ErrorTone::Overflow)?;
        let pictures = scaled.checked_add(BLOCK * 50).ok_or(ErrorTone::Overflow)? / (BLOCK * 100);
        pictures
            .max(1)
            .checked_mul(BLOCK)
            .ok_or(ErrorTone::Overflow)
    }

    fn drain_until(
        &mut self,
        destination: &mut impl Publisher,
        final_: bool,
        goal: usize,
    ) -> Result<(), ErrorTone<D::Error>> {
        let mut temporary = [0.0; BLOCK];
        loop {
            if !destination.current_state() {
                return self.cut_off();
            }
            let available_item = match self.dsp.available_item() {
                AvailableItems::Completed if final_ => break,
                AvailableItems::Samples(0) if !final_ => break,
                AvailableItems::Completed | AvailableItems::Samples(0) => {
                    return Err(ErrorTone::ContractDsp);
                }
                AvailableItems::Samples(quantity) => quantity,
            };
            // After compensating for the delay, do not read the future that has not yet been fed.
            let margin = goal.saturating_sub(self.restored_items);
            let upper_bound = self.discard_item.saturating_add(margin);
            if upper_bound == 0 {
                break;
            }
            let request = available_item.min(BLOCK).min(upper_bound);
            let n = self.retrieve(&mut temporary[..request])?;
            let discard_item = n.min(self.discard_item);
            self.discard_item -= discard_item;
            self.store_value(&temporary[discard_item..n], destination)?;
        }
        Ok(())
    }

    fn retrieve(&mut self, output_result: &mut [f32]) -> Result<usize, ErrorTone<D::Error>> {
        let n = self.dsp.retrieve(output_result);
        if n == 0 || n > output_result.len() {
            return Err(ErrorTone::ContractDsp);
        }
        Ok(n)
    }

    fn store_value(
        &mut self,
        samples: &[f32],
        destination: &mut impl Publisher,
    ) -> Result<(), ErrorTone<D::Error>> {
        for &demonstration in samples {
            self.frame_state[self.used] = demonstration;
            self.used += 1;
            self.restored_items += 1;
            if self.used == BLOCK {
                if !destination.publish_value(&self.frame_state) {
                    return self.cut_off();
                }
                self.used = 0;
            }
        }
        Ok(())
    }
}

impl DspTone for EngineRubberband {
    type Error = ErrorRubberband;

    fn reset(&mut self) {
        EngineRubberband::reset(self);
    }

    fn padding_initial(&self) -> usize {
        self.pad_initial()
    }

    fn initial_lag(&self) -> usize {
        self.initial_delay()
    }

    fn execute_processing(
        &mut self,
        input_entry: &[f32],
        last_entry: bool,
    ) -> Result<(), Self::Error> {
        EngineRubberband::execute_processing(self, input_entry, last_entry)
    }

    fn available_item(&self) -> AvailableItems {
        self.available_items()
    }

    fn retrieve(&mut self, output_result: &mut [f32]) -> usize {
        self.extract(output_result)
    }
}
