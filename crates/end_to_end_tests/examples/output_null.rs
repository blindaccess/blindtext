//! Measures Rust allocations and, optionally, cut in pipewire callbacks; does not measure latency.

#[cfg(target_os = "linux")]
#[path = "support/callback_measurement.rs"]
mod callback_measurement;

#[cfg(target_os = "linux")]
#[path = "support/native_output.rs"]
mod native_output;

#[cfg(target_os = "linux")]
mod linux {
    use crate::callback_measurement::MeasurementCallback;
    use crate::native_output::{
        Life, Outcome, Source, close_output, failure, link_gate, open_output, open_source, require,
        run_cycles, until,
    };
    use application_layer::AudioOutput;
    use ffi_linux::AllocatorCounter;
    use ffi_pipewire::{ConfigurationOutput, LibraryPipewire, ProcessAudio, StreamOutput};
    use infrastructure_audio::{ErrorStreamAudio, ProcessorAudio, SummaryAudio};
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};
    use std::thread::{self, ThreadId};
    use std::time::{Duration, Instant};

    const OLD: f32 = 0.0625;
    const NEW: f32 = 0.03125;
    // The old samples: some are heard, and the rest are still waiting when the cut comes.
    const HEARD: usize = 17;
    const QUEUED: usize = 128;
    const DISCARDED: usize = 64 - HEARD + QUEUED;
    const DELIVERED: usize = 192;
    // What a cycle without a cut plays.
    const PLAIN: usize = 1024;

    #[global_allocator]
    static ALLOCATOR: AllocatorCounter = AllocatorCounter;

    #[derive(Default)]
    struct Counters {
        samples: AtomicU64,
        no_zero: AtomicU64,
        maximum_bits: AtomicU32,
        unacceptable: AtomicBool,
        life: Life,
        /// What the discard of the old audio and the first delivery of the new one reserved.
        reservations_of_cut: AtomicUsize,
        measured_blocks: AtomicUsize,
    }

    /// The steps of a cut: the callback does some, and waits in silence for the ones of the control.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    enum Phase {
        /// The callback plays a part of the old audio.
        #[default]
        Partial,
        /// The control queues more old audio and cuts.
        Cut,
        /// The callback drops all the old audio.
        Discard,
        /// The control writes the new audio.
        Refill,
        /// The callback plays the new audio.
        Delivery,
        /// The callback has nothing left.
        Empty,
        Done,
    }

    const PHASES: [Phase; 7] = [
        Phase::Partial,
        Phase::Cut,
        Phase::Discard,
        Phase::Refill,
        Phase::Delivery,
        Phase::Empty,
        Phase::Done,
    ];

    // Only the fixture pauses consumption between phases; the callback never waits for the control.
    #[derive(Default)]
    struct ProtocolCutoff {
        phase: AtomicU8,
        error: AtomicBool,
    }

    impl ProtocolCutoff {
        fn phase(&self) -> Phase {
            PHASES[usize::from(self.phase.load(Ordering::Acquire))]
        }

        fn enter(&self, phase: Phase) {
            self.phase.store(phase as u8, Ordering::Release);
        }
    }

    struct ReceiverMeasured {
        processor: ProcessorAudio<64>,
        counters: Arc<Counters>,
        protocol_cutoff: Option<Arc<ProtocolCutoff>>,
        thread_control: ThreadId,
        cycle: u8,
        measurement: MeasurementCallback,
        /// What the phase has played in the callbacks before, because its samples may not fit in one.
        played: usize,
    }

    impl ReceiverMeasured {
        // Process a block and count what it reserves, whichever callback does it: the interval of the
        // first callbacks may be over by then. The first cycle reserves on purpose, to prove the count.
        fn measured(&mut self, output_result: &mut [f32]) -> SummaryAudio {
            let positive = self.cycle == 1;
            let (summary, reservations) = ffi_linux::count_reservations(|| {
                if positive {
                    std::hint::black_box(vec![0_u8; 4096]);
                }
                self.processor.execute_processing(output_result)
            });
            let count = &self.counters.reservations_of_cut;
            count.fetch_add(reservations, Ordering::Release);
            self.counters
                .measured_blocks
                .fetch_add(1, Ordering::Release);
            summary
        }

        /// Does the step of the callback, if it is its turn, and gives the turn to the next one.
        fn process_cutoff(&mut self, protocol: &ProtocolCutoff, block: &mut [f32]) {
            let (is_right, next) = match protocol.phase() {
                Phase::Partial => self.play(block, (HEARD, OLD), (Phase::Partial, Phase::Cut)),
                Phase::Discard if !block.is_empty() => (self.discard(block), Phase::Refill),
                Phase::Delivery => {
                    self.play(block, (DELIVERED, NEW), (Phase::Delivery, Phase::Empty))
                }
                // Confirms a callback after consuming the new generation.
                Phase::Empty | Phase::Done => (self.is_empty(block), Phase::Done),
                Phase::Cut | Phase::Refill | Phase::Discard => return block.fill(0.0),
            };
            if !is_right {
                protocol.error.store(true, Ordering::Release);
            }
            protocol.enter(next);
        }

        /// Plays what the block takes of exactly so many samples, all with the same value: a power of
        /// two is copied without rounding. Gives the next phase once all of them were played.
        fn play(
            &mut self,
            block: &mut [f32],
            (amount, value): (usize, f32),
            (phase, next): (Phase, Phase),
        ) -> (bool, Phase) {
            block.fill(0.0);
            let fits = block.len().min(amount - self.played);
            let part = &mut block[..fits];
            let summary = if phase == Phase::Delivery {
                self.measured(part)
            } else {
                self.processor.execute_processing(part)
            };
            let is_exact = part.iter().all(|one| one.to_bits() == value.to_bits())
                && (summary.copied_items, summary.dropped_items) == (fits, 0);
            self.played += fits;
            if self.played < amount {
                return (is_exact, phase);
            }
            self.played = 0;
            (is_exact, next)
        }

        fn discard(&mut self, block: &mut [f32]) -> bool {
            let summary = self.measured(block);
            is_silent(block) && (summary.copied_items, summary.dropped_items) == (0, DISCARDED)
        }

        fn is_empty(&mut self, block: &mut [f32]) -> bool {
            let summary = self.processor.execute_processing(block);
            is_silent(block) && (summary.copied_items, summary.dropped_items) == (0, 0)
        }

        /// Counts what sounds, and finds the samples that nobody sent.
        fn note_samples(&self, block: &[f32]) {
            let mut no_zero = 0_u64;
            let mut greatest = 0.0_f32;
            for sample in block {
                // without a cut there are no other samples than the ones that were sent
                let is_strange = self.protocol_cutoff.is_none() && !is_as_sent(*sample);
                if !sample.is_finite() || sample.abs() > 0.125 || is_strange {
                    self.counters.unacceptable.store(true, Ordering::Relaxed);
                }
                no_zero += u64::from(*sample != 0.0);
                greatest = greatest.max(sample.abs());
            }
            let counters = &self.counters;
            counters.no_zero.fetch_add(no_zero, Ordering::Relaxed);
            counters
                .maximum_bits
                .fetch_max(greatest.to_bits(), Ordering::Relaxed);
            counters
                .samples
                .fetch_add(block.len() as u64, Ordering::Relaxed);
        }
    }

    impl ProcessAudio for ReceiverMeasured {
        fn execute_processing(&mut self, output_result: &mut [f32]) {
            let mut _guard_measurement = self.measurement.guard_unwind();
            _guard_measurement = self
                .measurement
                .before_of_process(&self.counters.life.measurement, self.cycle == 1);
            match self.protocol_cutoff.clone() {
                Some(protocol) => self.process_cutoff(&protocol, output_result),
                None => ProcessAudio::execute_processing(&mut self.processor, output_result),
            }
            self.note_samples(output_result);
            self.counters.life.note_callback();
        }
    }

    impl Drop for ReceiverMeasured {
        fn drop(&mut self) {
            self.counters.life.note_drop(self.thread_control);
        }
    }

    fn is_silent(block: &[f32]) -> bool {
        block.iter().all(|sample| *sample == 0.0)
    }

    // Tell whether a sample is silence or the one that was sent.
    fn is_as_sent(sample: f32) -> bool {
        sample == 0.0 || sample.to_bits() == OLD.to_bits()
    }

    pub fn execute() -> Outcome {
        let test_cutoff = std::env::var("BLINDTEXT_PROBAR_CORTE").is_ok_and(|value| value == "1");
        run_cycles(|library, cycle| check_cycle(library, cycle, test_cutoff))
    }

    fn check_cycle(library: LibraryPipewire, cycle: u8, test_cutoff: bool) -> Outcome {
        let counters = Arc::new(Counters::default());
        let protocol = test_cutoff.then(|| Arc::new(ProtocolCutoff::default()));
        let amount = if test_cutoff { 64 } else { PLAIN };
        let (mut source, processor) = open_source::<64>(32, &vec![OLD; amount])?;
        let processor = ReceiverMeasured {
            processor,
            counters: Arc::clone(&counters),
            protocol_cutoff: protocol.clone(),
            thread_control: thread::current().id(),
            measurement: MeasurementCallback::default(),
            cycle,
            played: 0,
        };
        let gate = link_gate(cycle)?;
        let config = ConfigurationOutput::new(48_000, 128 * u32::from(cycle), 4096)?;
        let stream = open_output(library, config, processor, cycle)?;
        wait_callbacks(&stream, &gate, &counters, protocol.as_deref(), &mut source)?;
        let closed = close_output(stream, &counters.life)?;
        // The producer keeps the ring until the stream is closed.
        drop(source);
        check_samples(&counters, cycle, protocol.as_deref())?;
        Ok(closed.finish(cycle, &counters.life, &counters.samples)?)
    }

    /// Waits for the samples to sound and for the cut to end. The waits belong to the control,
    /// outside the callback and the measured allocator.
    fn wait_callbacks(
        stream: &StreamOutput<ReceiverMeasured>,
        gate: &Path,
        counters: &Counters,
        protocol: Option<&ProtocolCutoff>,
        source: &mut Source<64>,
    ) -> Outcome {
        let limit = Instant::now() + Duration::from_secs(8);
        let pause = Duration::from_millis(5);
        // The samples that have to sound before the end: without a cut, all of them.
        let least_sound = if protocol.is_some() { 1 } else { PLAIN as u64 };
        let outcome = until(limit, pause, "audio.plazo_callbacks_salida", || {
            if let Some(protocol) = protocol {
                control_cutoff(protocol, source)?;
            }
            let is_cut = protocol.is_none_or(|protocol| protocol.phase() == Phase::Done);
            let sounds = counters.no_zero.load(Ordering::Acquire) >= least_sound;
            let is_measured = counters.life.callbacks() >= 4 && counters.life.is_measured();
            Ok((is_cut && sounds && is_measured && gate.is_file()).then_some(()))
        });
        outcome.inspect_err(|_| {
            eprintln!(
                "estado {:?}, procesadas {}, callbacks {}, no_cero {}",
                stream.current_status(),
                stream.processed_items(),
                counters.life.callbacks(),
                counters.no_zero.load(Ordering::Acquire)
            );
        })
    }

    /// Does the step of the control, if it is its turn.
    fn control_cutoff(protocol: &ProtocolCutoff, source: &mut Source<64>) -> Outcome {
        let failed = protocol.error.load(Ordering::Acquire);
        require(!failed, "audio.protocolo_corte_invalido")?;
        match protocol.phase() {
            // The old queue is added only after the callback left the partial.
            Phase::Cut => {
                cut_queued(source)?;
                protocol.enter(Phase::Discard);
            }
            Phase::Refill => {
                source.fill(&[NEW; DELIVERED])?;
                protocol.enter(Phase::Delivery);
            }
            _ => {}
        }
        Ok(())
    }

    /// Cuts with audio in the queue; the old generation is no longer accepted.
    fn cut_queued(source: &mut Source<64>) -> Outcome {
        let old = source
            .control
            .current()
            .ok_or_else(|| failure("audio.marca_inicial_ausente"))?;
        source.fill(&[OLD; QUEUED])?;
        source.control.cut_off()?;
        let producer = &mut source.producer;
        let is_refused = producer.prepare_generation(&old)
            == Err(ErrorStreamAudio::GenerationObsolete)
            && producer.author(&[OLD]) == Err(ErrorStreamAudio::GenerationObsolete);
        Ok(require(is_refused, "audio.generacion_vieja_aceptada")?)
    }

    /// Everything that was sent sounded, with its own value, and nothing else did.
    fn check_samples(counters: &Counters, cycle: u8, protocol: Option<&ProtocolCutoff>) -> Outcome {
        let no_zero = counters.no_zero.load(Ordering::Acquire);
        let greatest = f32::from_bits(counters.maximum_bits.load(Ordering::Acquire));
        let strange = counters.unacceptable.load(Ordering::Acquire);
        require(!strange, "audio.muestras_ajenas")?;
        assert_eq!(greatest.to_bits(), OLD.to_bits());
        if let Some(protocol) = protocol {
            let is_whole =
                !protocol.error.load(Ordering::Acquire) && protocol.phase() == Phase::Done;
            require(is_whole, "audio.corte_nativo_incompleto")?;
            check_measured_cut(counters, cycle, no_zero);
        } else {
            assert_eq!(no_zero, PLAIN as u64);
        }
        println!("canal comprobado ciclo {cycle} no_cero {no_zero} maximo {greatest}");
        Ok(())
    }

    // The first cycle reserves on purpose in the blocks of the cut, and the second one in none.
    fn check_measured_cut(counters: &Counters, cycle: u8, no_zero: u64) {
        // the discard, and the delivery in as many blocks as it needs
        assert!(counters.measured_blocks.load(Ordering::Acquire) >= 2);
        let of_cut = counters.reservations_of_cut.load(Ordering::Acquire);
        assert_eq!(of_cut > 0, cycle == 1, "{of_cut}");
        assert_eq!(no_zero, (HEARD + DELIVERED) as u64);
        println!(
            "corte nativo comprobado ciclo {cycle} descartadas {DISCARDED} nuevas {DELIVERED}"
        );
    }

    #[cfg(test)]
    mod test_suite {
        use super::*;
        use infrastructure_audio::create_stream_audio;

        // Send these samples through the receiver, and tell whether it takes them as good.
        fn accepts(samples: &[f32]) -> bool {
            let (control, producer, processor) = create_stream_audio::<64>(32).unwrap();
            Source { control, producer }.fill(samples).unwrap();
            let counters = Arc::new(Counters::default());
            let mut receiver = ReceiverMeasured {
                processor,
                counters: Arc::clone(&counters),
                protocol_cutoff: None,
                thread_control: thread::current().id(),
                measurement: MeasurementCallback::default(),
                cycle: 2,
                played: 0,
            };
            // half of the block has nothing to say
            let mut output = [f32::NAN; 128];
            ProcessAudio::execute_processing(&mut receiver, &mut output);
            assert_eq!(output[..64], *samples);
            !counters.unacceptable.load(Ordering::Relaxed)
        }

        // The control cuts late, after the callbacks that are always measured. What the discard and the
        // first delivery reserve is counted all the same.
        #[test]
        fn a_late_cut_is_measured_too() {
            for cycle in [1, 2] {
                let (control, producer, processor) = create_stream_audio::<64>(32).unwrap();
                let mut source = Source { control, producer };
                source.fill(&[0.0625; 64]).unwrap();
                let counters = Arc::new(Counters::default());
                let protocol = Arc::new(ProtocolCutoff::default());
                let mut receiver = ReceiverMeasured {
                    processor,
                    counters: Arc::clone(&counters),
                    protocol_cutoff: Some(Arc::clone(&protocol)),
                    thread_control: thread::current().id(),
                    measurement: MeasurementCallback::default(),
                    cycle,
                    played: 0,
                };
                let mut output = [0.0; 256];
                let mut process = || ProcessAudio::execute_processing(&mut receiver, &mut output);
                for _ in 0..5 {
                    process();
                }
                source.fill(&[0.0625; 128]).unwrap();
                source.control.cut_off().unwrap();
                protocol.enter(Phase::Discard);
                process();
                source.fill(&[0.03125; 192]).unwrap();
                protocol.enter(Phase::Delivery);
                process();
                assert!(!protocol.error.load(Ordering::Acquire));
                assert_eq!(counters.measured_blocks.load(Ordering::Acquire), 2);
                let of_cut = counters.reservations_of_cut.load(Ordering::Acquire);
                assert_eq!(of_cut, if cycle == 1 { 2 } else { 0 });
            }
        }

        // The server may ask for blocks that do not take a whole phase, and an old sample is still seen.
        #[test]
        fn small_blocks_play_the_whole_cut() {
            for (sizes, is_stale) in [
                ([128, 128], false),
                ([256, 256], false),
                ([128, 256], false),
                ([128, 128], true),
            ] {
                let (control, producer, processor) = create_stream_audio::<64>(32).unwrap();
                let mut source = Source { control, producer };
                source.fill(&[OLD; 64]).unwrap();
                let counters = Arc::new(Counters::default());
                let protocol = Arc::new(ProtocolCutoff::default());
                let mut receiver = ReceiverMeasured {
                    processor,
                    counters: Arc::clone(&counters),
                    protocol_cutoff: Some(Arc::clone(&protocol)),
                    thread_control: thread::current().id(),
                    measurement: MeasurementCallback::default(),
                    cycle: 2,
                    played: 0,
                };
                for size in sizes.into_iter().cycle().take(24) {
                    ProcessAudio::execute_processing(&mut receiver, &mut vec![1.0; size]);
                    match protocol.phase() {
                        Phase::Cut => {
                            cut_queued(&mut source).unwrap();
                            protocol.enter(Phase::Discard);
                        }
                        Phase::Refill => {
                            let mut samples = [NEW; DELIVERED];
                            samples[150] = if is_stale { OLD } else { NEW };
                            source.fill(&samples).unwrap();
                            protocol.enter(Phase::Delivery);
                        }
                        _ => {}
                    }
                }
                assert_eq!(
                    protocol.error.load(Ordering::Acquire),
                    is_stale,
                    "{sizes:?}"
                );
                assert_eq!(protocol.phase(), Phase::Done);
            }
        }

        #[test]
        fn another_amplitude_or_sign_is_not_what_was_sent() {
            assert!(accepts(&[0.0625; 64]));
            let mut quiet = [0.01; 64];
            quiet[0] = 0.0625;
            assert!(!accepts(&quiet));
            assert!(!accepts(&[-0.0625; 64]));
        }
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}

#[cfg(not(target_os = "linux"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    Err("audio.prueba_salida_requiere_linux".into())
}
