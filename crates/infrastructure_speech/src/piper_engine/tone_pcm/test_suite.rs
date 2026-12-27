use super::*;
use std::collections::VecDeque;

#[derive(Default)]
struct Echo {
    pending_queue: VecDeque<f32>,
    final_: bool,
    lose: usize,
    hold: bool,
}
impl DspTone for Echo {
    type Error = ();
    fn reset(&mut self) {
        self.pending_queue.clear();
        self.final_ = false;
    }
    fn padding_initial(&self) -> usize {
        300
    }
    fn initial_lag(&self) -> usize {
        300
    }
    fn execute_processing(&mut self, input_entry: &[f32], final_: bool) -> Result<(), ()> {
        assert!(input_entry.len() <= BLOCK);
        self.pending_queue.extend(input_entry.iter().copied());
        self.final_ = final_;
        if final_ {
            for _ in 0..self.lose {
                self.pending_queue.pop_back();
            }
        }
        Ok(())
    }
    fn available_item(&self) -> AvailableItems {
        if self.hold && !self.final_ {
            AvailableItems::Samples(0)
        } else if self.pending_queue.is_empty() && self.final_ {
            AvailableItems::Completed
        } else {
            AvailableItems::Samples(self.pending_queue.len())
        }
    }
    fn retrieve(&mut self, output_result: &mut [f32]) -> usize {
        for s in output_result.iter_mut() {
            *s = self.pending_queue.pop_front().unwrap();
        }
        output_result.len()
    }
}
struct Recipient {
    audio: Vec<f32>,
    current_state: bool,
    upper_bound: usize,
}
impl Publisher for Recipient {
    fn current_state(&mut self) -> bool {
        self.current_state
    }
    fn publish_value(&mut self, frame_state: &[f32; BLOCK]) -> bool {
        if self.audio.len() >= self.upper_bound {
            return false;
        }
        self.audio.extend_from_slice(frame_state);
        true
    }
}
fn receiver() -> Recipient {
    Recipient {
        audio: Vec::new(),
        current_state: true,
        upper_bound: usize::MAX,
    }
}

struct Scaler {
    percentage: usize,
    input_entry: usize,
    pending_queue: VecDeque<f32>,
    final_: bool,
}
impl DspTone for Scaler {
    type Error = ();
    fn reset(&mut self) {
        self.input_entry = 0;
        self.pending_queue.clear();
        self.final_ = false;
    }
    fn padding_initial(&self) -> usize {
        512
    }
    fn initial_lag(&self) -> usize {
        512 * self.percentage / 100
    }
    fn execute_processing(&mut self, input_entry: &[f32], final_: bool) -> Result<(), ()> {
        for &demonstration in input_entry {
            let before = self.input_entry * self.percentage / 100;
            self.input_entry += 1;
            let after = self.input_entry * self.percentage / 100;
            self.pending_queue
                .extend(std::iter::repeat_n(demonstration, after - before));
        }
        self.final_ = final_;
        Ok(())
    }
    fn available_item(&self) -> AvailableItems {
        if self.pending_queue.is_empty() && self.final_ {
            AvailableItems::Completed
        } else {
            AvailableItems::Samples(self.pending_queue.len())
        }
    }
    fn retrieve(&mut self, output_result: &mut [f32]) -> usize {
        for demonstration in output_result.iter_mut() {
            *demonstration = self.pending_queue.pop_front().unwrap();
        }
        output_result.len()
    }
}

fn scaler(percentage: usize) -> Scaler {
    Scaler {
        percentage,
        input_entry: 0,
        pending_queue: VecDeque::new(),
        final_: false,
    }
}

#[test]
fn rounds_duration_both_ways_without_overpublishing() {
    for (percentage, pictures) in [(55_u8, 1), (150, 2)] {
        let mut t = TonePcm::new_item(scaler(usize::from(percentage)), percentage);
        let mut r = receiver();
        t.launch(&mut r).unwrap();
        t.feed_input(&[7.; BLOCK], &mut r).unwrap();
        assert!(r.audio.len() <= BLOCK * pictures);
        t.finalize(&mut r).unwrap();
        assert_eq!(r.audio.len(), BLOCK * pictures);
        assert!(r.audio.iter().any(|m| m.to_bits() == 7.0_f32.to_bits()));
    }
}

#[test]
fn partial_frame_is_discarded_and_generation_advances() {
    let mut t = TonePcm::new_item(scaler(55), 55);
    let mut r = receiver();
    t.launch(&mut r).unwrap();
    t.feed_input(&[1.; BLOCK * 2], &mut r).unwrap();
    assert_eq!(r.audio.len(), BLOCK);
    t.finalize(&mut r).unwrap();
    assert_eq!(r.audio.len(), BLOCK);
    r.audio.clear();
    t.launch(&mut r).unwrap();
    t.feed_input(&[2.; BLOCK * 2], &mut r).unwrap();
    t.finalize(&mut r).unwrap();
    assert_eq!(r.audio, vec![2.; BLOCK]);
}

#[test]
fn arbitrary_spans_preserve_exact_duration() {
    let mut t = TonePcm::new_item(Echo::default(), 100);
    let mut r = receiver();
    let project_data: Vec<_> = (0_u16..768).map(f32::from).collect();
    t.launch(&mut r).unwrap();
    for audio_chunk in project_data.chunks(137) {
        t.feed_input(audio_chunk, &mut r).unwrap();
    }
    t.finalize(&mut r).unwrap();
    assert_eq!(r.audio, project_data);
}
#[test]
fn cutoff_resets_state_without_mixing_commands() {
    let mut t = TonePcm::new_item(Echo::default(), 100);
    let mut r = receiver();
    r.upper_bound = 0;
    t.launch(&mut r).unwrap();
    assert_eq!(t.feed_input(&[1.; BLOCK], &mut r), Err(ErrorTone::Cut));
    r.upper_bound = usize::MAX;
    t.launch(&mut r).unwrap();
    t.feed_input(&[2.; BLOCK], &mut r).unwrap();
    t.finalize(&mut r).unwrap();
    assert_eq!(r.audio, vec![2.; BLOCK]);
}
#[test]
fn rejects_incomplete_duration() {
    let mut t = TonePcm::new_item(Echo::default(), 100);
    let mut r = receiver();
    t.launch(&mut r).unwrap();
    t.feed_input(&[3.; 255], &mut r).unwrap();
    assert_eq!(t.finalize(&mut r), Err(ErrorTone::InputIncomplete));
}
#[test]
fn empties_on_finalization_and_detects_insufficient_output() {
    let mut t = TonePcm::new_item(
        Echo {
            hold: true,
            ..Echo::default()
        },
        100,
    );
    let mut r = receiver();
    t.launch(&mut r).unwrap();
    t.feed_input(&[4.; BLOCK], &mut r).unwrap();
    assert_eq!(r.audio, [] as [f32; 0]);
    t.finalize(&mut r).unwrap();
    assert_eq!(r.audio, vec![4.; BLOCK]);
    let mut t = TonePcm::new_item(
        Echo {
            hold: true,
            lose: 301,
            ..Echo::default()
        },
        100,
    );
    let mut r = receiver();
    t.launch(&mut r).unwrap();
    t.feed_input(&[4.; BLOCK], &mut r).unwrap();
    assert_eq!(t.finalize(&mut r), Err(ErrorTone::OutputInsufficient));
    assert_eq!(r.audio, [] as [f32; 0]);
}

// The pace of the voice relies on this measure, and it has more than one block of reserve.
#[test]
fn the_trial_finds_the_most_audio_that_rubber_band_keeps() {
    for percentage in [57_u8, 80, 150] {
        let ratio = f64::from(percentage) / 100.0;
        let dsp = EngineRubberband::prepare(22_050, 1.0, ratio).unwrap();
        let mut t = TonePcm::new_item(dsp, percentage);
        let held = t.measure_held().unwrap();
        let mut r = receiver();
        t.launch(&mut r).unwrap();
        for blocks in 1..=4 * TRIAL {
            t.feed_input(&[0.1; BLOCK], &mut r).unwrap();
            let complete = blocks * BLOCK * usize::from(percentage) / 100;
            assert!(r.audio.len() + held + BLOCK > complete);
        }
    }
}
