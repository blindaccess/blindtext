//! bounded mono transition for a voice cut.
//!
//! this helper only generates a synthetic tail from the last sample already delivered and
//! attenuates the voice of a new generation as it enters. it does not retain nor re-read samples of
//! the cut generation.

use super::mix::FadeCutoff;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OperatingMode {
    Directo,
    Output,
    WaitInput,
    Input,
}

/// mono fade state in the audio processing path.
///
/// configuring with zero duration keeps the direct behavior. positive durations must be between 2
/// and 4096 samples; validation belongs to the caller.
pub(crate) struct FadeMono {
    duration: usize,
    last_item: f32,
    origin_state: f32,
    operation_mode: OperatingMode,
    ramp: FadeCutoff,
}

impl FadeMono {
    /// creates the direct state, compatible with the default configuration.
    pub(crate) const fn new_item() -> Self {
        Self {
            duration: 0,
            last_item: 0.0,
            origin_state: 0.0,
            operation_mode: OperatingMode::Directo,
            ramp: FadeCutoff::without_cutoff(),
        }
    }

    /// configures the already validated duration and discards any ramp in progress.
    pub(crate) fn configure(&mut self, samples: usize) {
        self.duration = samples;
        self.last_item = 0.0;
        self.origin_state = 0.0;
        self.operation_mode = OperatingMode::Directo;
        self.ramp.resume();
    }

    /// starts the output from the last sample actually emitted.
    pub(crate) fn cut_off(&mut self) {
        if self.duration == 0 {
            self.mute_audio();
        } else if self.operation_mode == OperatingMode::Output
            || self.operation_mode == OperatingMode::WaitInput
        {
            // a burst of cuts must not prolong a tail already started.
        } else if self.last_item == 0.0 {
            self.origin_state = 0.0;
            self.operation_mode = OperatingMode::WaitInput;
            self.ramp.resume();
        } else {
            self.origin_state = self.last_item;
            self.ramp.resume();
            self.ramp.launch(self.duration);
            self.operation_mode = OperatingMode::Output;
        }
    }

    /// Records silence underflow after the caller has used up the real samples.
    pub(crate) fn register_silence(&mut self) {
        self.last_item = 0.0;
        if self.operation_mode == OperatingMode::Input {
            self.ramp.resume();
            self.operation_mode = OperatingMode::WaitInput;
        }
    }

    /// Silences at once, keeping the configured duration.
    pub(crate) fn mute_audio(&mut self) {
        self.last_item = 0.0;
        self.origin_state = 0.0;
        self.operation_mode = OperatingMode::Directo;
        self.ramp.resume();
    }

    /// Fills the available prefix with the synthetic tail of the cut.
    ///
    /// Leaves the rest of the destination untouched so the caller can write samples of a new
    /// generation there. Returns how many frames it produced.
    pub(crate) fn fill_output_cutoff(&mut self, output_result: &mut [f32]) -> usize {
        if self.operation_mode != OperatingMode::Output {
            return 0;
        }
        let mut written_records = 0;
        for demonstration in output_result {
            if self.ramp.completed_record() {
                self.operation_mode = OperatingMode::WaitInput;
                break;
            }
            let input_value = f64::from(self.origin_state) * self.ramp.gain();
            // The gain of FundidoCorte is bounded to [0, 1]; the source is a finite f32.
            #[allow(clippy::cast_possible_truncation)]
            let input_value = input_value as f32;
            *demonstration = input_value;
            self.last_item = input_value;
            written_records += 1;
            self.ramp.move_ahead();
            if self.ramp.completed_record() {
                self.operation_mode = OperatingMode::WaitInput;
                break;
            }
        }
        written_records
    }

    /// Copies mono samples and applies the gradual input to a new generation.
    ///
    /// The caller guarantees equal lengths and only passes new samples here, never the pending tail
    /// of the cut generation. It must first drain the synthetic output with `llenar_salida_corte`;
    /// nothing is copied while the mode is output.
    pub(crate) fn copy_contents(&mut self, input_entry: &[f32], output_result: &mut [f32]) {
        #[cfg(test)]
        assert_eq!(input_entry.len(), output_result.len());

        if input_entry.is_empty() {
            return;
        }
        if self.operation_mode == OperatingMode::WaitInput {
            self.ramp.resume();
            self.ramp.launch(self.duration);
            self.operation_mode = OperatingMode::Input;
        }
        if self.operation_mode == OperatingMode::Input {
            for (&demonstration, destination) in input_entry.iter().zip(output_result) {
                if self.ramp.completed_record() {
                    self.operation_mode = OperatingMode::Directo;
                    *destination = demonstration;
                    self.last_item = demonstration;
                } else {
                    let gain = 1.0 - self.ramp.gain();
                    let input_value = f64::from(demonstration) * gain;
                    // The input gain is bounded to [0, 1].
                    #[allow(clippy::cast_possible_truncation)]
                    let input_value = input_value as f32;
                    *destination = input_value;
                    self.last_item = input_value;
                    self.ramp.move_ahead();
                    if self.ramp.completed_record() {
                        self.operation_mode = OperatingMode::Directo;
                    }
                }
            }
        } else {
            output_result.copy_from_slice(input_entry);
            if let Some(&last_item) = input_entry.last() {
                self.last_item = last_item;
            }
        }
    }
}

impl Default for FadeMono {
    fn default() -> Self {
        Self::new_item()
    }
}

#[cfg(test)]
mod test_suite {
    use super::FadeMono;

    #[test]
    fn synthetic_output_and_input_persist_across_buffers() {
        let mut fade = FadeMono::new_item();
        fade.configure(3);
        let mut emitted_events = [0.0; 1];
        fade.copy_contents(&[0.9], &mut emitted_events);
        fade.cut_off();

        let mut first_entry = [7.0; 1];
        assert_eq!(fade.fill_output_cutoff(&mut first_entry), 1);
        assert_eq!(first_entry, [0.9]);
        let mut second_entry = [7.0; 2];
        assert_eq!(fade.fill_output_cutoff(&mut second_entry), 2);
        assert_eq!(second_entry, [0.45, 0.0]);

        let mut input_entry = [0.0; 1];
        fade.copy_contents(&[0.6], &mut input_entry);
        assert_eq!(input_entry, [0.0]);
        let mut input_final = [0.0; 2];
        fade.copy_contents(&[0.6, 0.6], &mut input_final);
        assert_eq!(input_final, [0.3, 0.6]);
    }

    #[test]
    fn repeated_cutoff_does_not_restart_or_extend_ramp() {
        let mut fade = FadeMono::new_item();
        fade.configure(3);
        let mut emitted_events = [0.0; 1];
        fade.copy_contents(&[0.8], &mut emitted_events);
        fade.cut_off();
        assert_eq!(fade.fill_output_cutoff(&mut emitted_events), 1);
        assert_eq!(emitted_events, [0.8]);
        fade.cut_off();

        let mut pending_queue = [0.0; 3];
        assert_eq!(fade.fill_output_cutoff(&mut pending_queue), 2);
        assert_eq!(pending_queue, [0.4, 0.0, 0.0]);
    }

    #[test]
    fn cutoff_during_input_starts_at_last_emitted_sample() {
        let mut fade = FadeMono::new_item();
        fade.configure(3);
        fade.cut_off();
        let mut new_instance = [0.0; 2];
        fade.copy_contents(&[0.8, 0.8], &mut new_instance);
        assert_eq!(new_instance, [0.0, 0.4]);
        fade.cut_off();

        let mut pending_queue = [0.0; 3];
        assert_eq!(fade.fill_output_cutoff(&mut pending_queue), 3);
        assert_eq!(pending_queue, [0.4, 0.2, 0.0]);
    }

    #[test]
    fn input_underflow_resets_input_without_changing_direct_mode() {
        let mut fade = FadeMono::new_item();
        fade.configure(3);
        fade.cut_off();
        let mut input_entry = [0.0; 1];
        fade.copy_contents(&[0.6], &mut input_entry);
        assert_eq!(input_entry, [0.0]);
        fade.register_silence();
        let mut reentry = [0.0; 3];
        fade.copy_contents(&[0.6; 3], &mut reentry);
        assert_eq!(reentry, [0.0, 0.3, 0.6]);

        fade.register_silence();
        let mut straight = [0.0; 1];
        fade.copy_contents(&[0.25], &mut straight);
        assert_eq!(straight, [0.25]);
    }

    #[test]
    fn mute_and_zero_duration_do_not_queue_and_default_copies_directly() {
        let mut fade = FadeMono::default();
        let mut output_result = [0.0; 2];
        fade.copy_contents(&[0.25, 0.75], &mut output_result);
        assert_eq!(output_result, [0.25, 0.75]);

        fade.configure(4);
        fade.copy_contents(&[0.5], &mut output_result[..1]);
        fade.mute_audio();
        assert_eq!(fade.fill_output_cutoff(&mut output_result), 0);
        fade.copy_contents(&[0.7], &mut output_result[..1]);
        assert_eq!(output_result[0], 0.7);

        fade.configure(0);
        fade.copy_contents(&[0.4], &mut output_result[..1]);
        fade.cut_off();
        assert_eq!(fade.fill_output_cutoff(&mut output_result), 0);
    }
    #[test]
    fn saves_last_direct_input_when_input_ends_mid_buffer() {
        let mut fade = FadeMono::new_item();
        fade.configure(3);
        fade.cut_off();
        let mut output_result = [0.0; 4];
        fade.copy_contents(&[0.25, 0.5, 0.75, 1.0], &mut output_result);
        assert_eq!(output_result, [0.0, 0.25, 0.75, 1.0]);
        fade.cut_off();
        let mut first_entry = [0.0];
        assert_eq!(fade.fill_output_cutoff(&mut first_entry), 1);
        assert_eq!(first_entry, [1.0]);
    }
}
