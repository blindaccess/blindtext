//! Measures Rust allocations and, optionally, cut in pipewire callbacks; does not measure latency.

#[cfg(target_os = "linux")]
#[path = "support/callback_measurement.rs"]
mod callback_measurement;

#[cfg(target_os = "linux")]
mod linux {
    use std::error::Error;
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};
    use std::thread::{self, ThreadId};
    use std::time::{Duration, Instant};

    use super::callback_measurement::{MeasurementCallback, ResultMeasurement};
    use application_layer::AudioOutput;
    use ffi_linux::AllocatorCounter;
    use ffi_pipewire::{ConfigurationOutput, LibraryPipewire, ProcessAudio, StreamOutput};
    use infrastructure_audio::{
        ControlAudio, ErrorStreamAudio, MarkAudio, ProcessorAudio, ProducerAudio, SummaryAudio,
        create_stream_audio,
    };

    #[global_allocator]
    static ALLOCATOR: AllocatorCounter = AllocatorCounter;

    #[derive(Default)]
    struct Counters {
        callbacks: AtomicU64,
        samples: AtomicU64,
        no_zero: AtomicU64,
        maximum_bits: AtomicU32,
        unacceptable: AtomicBool,
        destroyed: AtomicU64,
        destructor_other_thread: AtomicBool,
        measurement: ResultMeasurement,
        /// What the discard of the old audio and the first delivery of the new one reserved.
        reservations_of_cut: AtomicUsize,
        measured_blocks: AtomicUsize,
    }

    // Only the fixture pauses consumption between phases; the callback never waits for the control.
    #[derive(Default)]
    struct ProtocolCutoff {
        phase: AtomicU8,
        error: AtomicBool,
        dropped_items: AtomicUsize,
        new_items: AtomicUsize,
        generations_ok: AtomicBool,
    }

    struct ReceiverMeasured {
        processor: ProcessorAudio<64>,
        counters: Arc<Counters>,
        protocol_cutoff: Option<Arc<ProtocolCutoff>>,
        thread_control: ThreadId,
        cycle: u8,
        measurement: MeasurementCallback,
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

        fn process_cutoff(&mut self, output_result: &mut [f32]) -> bool {
            let Some(protocol) = self.protocol_cutoff.clone() else {
                return false;
            };
            let phase = protocol.phase.load(Ordering::Acquire);
            match phase {
                0 => {
                    if output_result.len() < 17 {
                        protocol.error.store(true, Ordering::Relaxed);
                        output_result.fill(0.0);
                    } else {
                        // Verifies exact copy of powers of two, without mixer rounding.
                        let summary = self.processor.execute_processing(&mut output_result[..17]);
                        if summary.copied_items != 17
                            || summary.dropped_items != 0
                            || output_result[..17].iter().any(|demonstration| {
                                demonstration.to_bits() != 0.0625_f32.to_bits()
                            })
                        {
                            protocol.error.store(true, Ordering::Release);
                        }
                        output_result[17..].fill(0.0);
                    }
                    // The control adds old queue only after leaving the partial.
                    protocol.phase.store(1, Ordering::Release);
                }
                1 | 3 => output_result.fill(0.0),
                2 => {
                    if output_result.is_empty() {
                        output_result.fill(0.0);
                    } else {
                        let summary = self.measured(output_result);
                        if summary.copied_items != 0
                            || summary.dropped_items != 175
                            || output_result
                                .iter()
                                .any(|demonstration| *demonstration != 0.0)
                        {
                            protocol.error.store(true, Ordering::Release);
                        }
                        protocol
                            .dropped_items
                            .store(summary.dropped_items, Ordering::Relaxed);
                        protocol.phase.store(3, Ordering::Release);
                    }
                }
                4 => {
                    if output_result.len() < 192 {
                        protocol.error.store(true, Ordering::Relaxed);
                        output_result.fill(0.0);
                        protocol.phase.store(5, Ordering::Release);
                    } else {
                        let summary = self.measured(&mut output_result[..192]);
                        if summary.copied_items != 192
                            || summary.dropped_items != 0
                            || output_result[..192].iter().any(|demonstration| {
                                demonstration.to_bits() != 0.03125_f32.to_bits()
                            })
                            || output_result[192..]
                                .iter()
                                .any(|demonstration| *demonstration != 0.0)
                        {
                            protocol.error.store(true, Ordering::Release);
                        }
                        protocol
                            .new_items
                            .store(summary.copied_items, Ordering::Relaxed);
                        protocol.phase.store(5, Ordering::Release);
                    }
                }
                5 | 6 => {
                    let summary = self.processor.execute_processing(output_result);
                    if summary.copied_items != 0
                        || summary.dropped_items != 0
                        || output_result
                            .iter()
                            .any(|demonstration| *demonstration != 0.0)
                    {
                        protocol.error.store(true, Ordering::Release);
                    }
                    // Confirms a callback after consuming the new generation.
                    protocol.phase.store(6, Ordering::Release);
                }
                _ => {
                    protocol.error.store(true, Ordering::Relaxed);
                    output_result.fill(0.0);
                }
            }
            true
        }
    }

    impl ProcessAudio for ReceiverMeasured {
        fn execute_processing(&mut self, output_result: &mut [f32]) {
            let mut _guard_measurement = self.measurement.guard_unwind();
            _guard_measurement = self
                .measurement
                .before_of_process(&self.counters.measurement, self.cycle == 1);
            if !self.process_cutoff(output_result) {
                ffi_pipewire::ProcessAudio::execute_processing(&mut self.processor, output_result);
            }
            let mut no_zero = 0_u64;
            let mut greatest = 0.0_f32;
            for demonstration in output_result.iter() {
                let amplitude = demonstration.abs();
                // without a cut there are no other samples than the ones that were sent
                let is_strange = self.protocol_cutoff.is_none() && !is_as_sent(*demonstration);
                if !demonstration.is_finite() || amplitude > 0.125 || is_strange {
                    self.counters.unacceptable.store(true, Ordering::Relaxed);
                }
                if amplitude > 0.0 {
                    no_zero += 1;
                }
                greatest = greatest.max(amplitude);
            }
            self.counters.no_zero.fetch_add(no_zero, Ordering::Relaxed);
            self.counters
                .maximum_bits
                .fetch_max(greatest.to_bits(), Ordering::Relaxed);
            self.counters
                .samples
                .fetch_add(output_result.len() as u64, Ordering::Relaxed);
            self.counters.callbacks.fetch_add(1, Ordering::Release);
        }
    }

    impl Drop for ReceiverMeasured {
        fn drop(&mut self) {
            self.counters.destructor_other_thread.store(
                thread::current().id() != self.thread_control,
                Ordering::Release,
            );
            self.counters.destroyed.fetch_add(1, Ordering::Release);
        }
    }

    pub fn execute() -> Result<(), Box<dyn Error>> {
        let test_cutoff =
            std::env::var("BLINDTEXT_PROBAR_CORTE").is_ok_and(|input_value| input_value == "1");
        let library = LibraryPipewire::load_data()?;
        for cycle in 1..=2 {
            check_cycle(library, cycle, test_cutoff)?;
        }
        println!(
            "salida nula comprobada ciclos 2; reservas rust medidas, sin latencia ni malloc c"
        );
        Ok(())
    }

    // The waits belong to the control, outside the callback and the measured allocator.
    fn wait_callbacks(
        audio_stream: &StreamOutput<ReceiverMeasured>,
        gate: &Path,
        counters: &Counters,
        protocol_cutoff: Option<&ProtocolCutoff>,
        control: &ControlAudio,
        producer: &mut ProducerAudio<64>,
        mark: &MarkAudio,
    ) -> Result<(), Box<dyn Error>> {
        let upper_bound = Instant::now() + Duration::from_secs(8);
        let mut mark_new = None;
        loop {
            if let Some(protocol) = protocol_cutoff {
                if protocol.error.load(Ordering::Acquire) {
                    return Err(std::io::Error::other("audio.protocolo_corte_invalido").into());
                }
                match protocol.phase.load(Ordering::Acquire) {
                    1 => {
                        if producer.author(&[0.0625; 128])? != 128 {
                            return Err(
                                std::io::Error::other("audio.muestras_viejas_incompletas").into()
                            );
                        }
                        let new_instance = control.cut_off()?;
                        if !matches!(
                            producer.prepare_generation(mark),
                            Err(ErrorStreamAudio::GenerationObsolete)
                        ) || !matches!(
                            producer.author(&[0.0625]),
                            Err(ErrorStreamAudio::GenerationObsolete)
                        ) {
                            protocol.error.store(true, Ordering::Release);
                            return Err(
                                std::io::Error::other("audio.generacion_vieja_aceptada").into()
                            );
                        }
                        mark_new = Some(new_instance);
                        protocol.phase.store(2, Ordering::Release);
                    }
                    3 => {
                        let new_instance = mark_new
                            .as_ref()
                            .ok_or_else(|| std::io::Error::other("audio.marca_nueva_ausente"))?;
                        producer.prepare_generation(new_instance)?;
                        if producer.author(&[0.03125; 192])? != 192 {
                            protocol.error.store(true, Ordering::Release);
                            return Err(
                                std::io::Error::other("audio.muestras_nuevas_incompletas").into()
                            );
                        }
                        protocol.generations_ok.store(true, Ordering::Release);
                        protocol.phase.store(4, Ordering::Release);
                    }
                    _ => {}
                }
            }
            let cutoff_complete = protocol_cutoff.as_ref().is_none_or(|protocol| {
                protocol.phase.load(Ordering::Acquire) == 6
                    && protocol.generations_ok.load(Ordering::Acquire)
            });
            if gate.is_file()
                && counters.callbacks.load(Ordering::Acquire) >= 4
                && counters.no_zero.load(Ordering::Acquire) >= least_sound(protocol_cutoff)
                && counters
                    .measurement
                    .measurement_finished
                    .load(Ordering::Acquire)
                && cutoff_complete
            {
                break;
            }
            if Instant::now() >= upper_bound {
                eprintln!(
                    "estado {:?}, procesadas {}, callbacks {}, no_cero {}",
                    audio_stream.current_status(),
                    audio_stream.processed_items(),
                    counters.callbacks.load(Ordering::Acquire),
                    counters.no_zero.load(Ordering::Acquire)
                );
                return Err(std::io::Error::other("audio.plazo_callbacks_salida").into());
            }
            thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }

    fn prepare_gate(cycle: u8) -> Result<PathBuf, Box<dyn Error>> {
        let runtime = PathBuf::from(std::env::var("XDG_RUNTIME_DIR")?);
        let parent_private = runtime
            .parent()
            .and_then(std::path::Path::file_name)
            .and_then(|object_name| object_name.to_str())
            .is_some_and(|object_name| object_name.starts_with("blindtext-sesion-audio."));
        if !runtime.is_absolute()
            || !runtime.is_dir()
            || runtime
                .file_name()
                .is_none_or(|object_name| object_name != "runtime")
            || !parent_private
        {
            return Err(std::io::Error::other("audio.runtime_no_privado").into());
        }
        let gate = runtime.join(format!("salida-enlazada-{cycle}"));
        if gate.exists() {
            return Err(std::io::Error::other("audio.gate_preexistente").into());
        }
        Ok(gate)
    }

    // Tell whether a sample is silence or the one that was sent.
    fn is_as_sent(sample: f32) -> bool {
        sample == 0.0 || sample.to_bits() == 0.0625_f32.to_bits()
    }

    // Without a cut every sample sounds, with its own value.
    fn check_sound(test_cutoff: bool, no_zero: u64, greatest: f32) {
        if test_cutoff {
            assert!(no_zero > 0 && greatest > 0.0 && greatest <= 0.125);
        } else {
            assert_eq!(no_zero, 1024);
            assert_eq!(greatest.to_bits(), 0.0625_f32.to_bits());
        }
    }

    // The samples that have to sound before the end: without a cut, all of them.
    fn least_sound(protocol_cutoff: Option<&ProtocolCutoff>) -> u64 {
        if protocol_cutoff.is_some() { 1 } else { 1024 }
    }

    // The first cycle reserves on purpose in both blocks of the cut, and the second one in none.
    fn check_measured_cut(counters: &Counters, cycle: u8, no_zero: u64) {
        assert_eq!(counters.measured_blocks.load(Ordering::Acquire), 2);
        let of_cut = counters.reservations_of_cut.load(Ordering::Acquire);
        assert_eq!(of_cut > 0, cycle == 1, "{of_cut}");
        assert_eq!(no_zero, 209);
        println!("corte nativo comprobado ciclo {cycle} descartadas 175 nuevas 192");
    }

    fn check_cycle(
        library: LibraryPipewire,
        cycle: u8,
        test_cutoff: bool,
    ) -> Result<(), Box<dyn Error>> {
        let counters = Arc::new(Counters::default());
        let protocol_cutoff = test_cutoff.then(|| Arc::new(ProtocolCutoff::default()));
        let (control, mut producer, processor) = create_stream_audio::<64>(32)?;
        let mark = control
            .current_item()
            .ok_or_else(|| std::io::Error::other("audio.marca_inicial_ausente"))?;
        producer.prepare_generation(&mark)?;
        let amount_initial = if test_cutoff { 64 } else { 1024 };
        let starting = [0.0625_f32; 1024];
        assert_eq!(
            producer.author(&starting[..amount_initial])?,
            amount_initial
        );
        let processor = ReceiverMeasured {
            processor,
            counters: Arc::clone(&counters),
            protocol_cutoff: protocol_cutoff.as_ref().map(Arc::clone),
            thread_control: thread::current().id(),
            measurement: MeasurementCallback::default(),
            cycle,
        };
        let gate = prepare_gate(cycle)?;
        let configuration = ConfigurationOutput::new(48_000, 128 * u32::from(cycle), 4096)?;
        let mut audio_stream = StreamOutput::new(&library, configuration, processor)?;
        println!("salida preparada pid {} ciclo {cycle}", std::process::id());
        std::io::stdout().flush()?;
        wait_callbacks(
            &audio_stream,
            &gate,
            &counters,
            protocol_cutoff.as_deref(),
            &control,
            &mut producer,
            &mark,
        )?;
        if counters
            .measurement
            .error_measurement
            .load(Ordering::Acquire)
        {
            return Err(std::io::Error::other("audio.error_medicion_reservas").into());
        }
        assert!(counters.samples.load(Ordering::Acquire) > 0);
        assert!(!counters.unacceptable.load(Ordering::Acquire));
        assert_eq!(counters.destroyed.load(Ordering::Acquire), 0);
        let processed_items = audio_stream.processed_items();
        assert!(processed_items > 0);
        audio_stream.shut()?;
        let callbacks_closed = counters.callbacks.load(Ordering::Acquire);
        audio_stream.shut()?;
        thread::sleep(Duration::from_millis(20));
        assert_eq!(counters.callbacks.load(Ordering::Acquire), callbacks_closed);
        drop(audio_stream);
        // The producer keeps the ring until the stream is closed.
        drop(producer);
        assert_eq!(counters.destroyed.load(Ordering::Acquire), 1);
        assert!(!counters.destructor_other_thread.load(Ordering::Acquire));
        if protocol_cutoff.as_ref().is_some_and(|protocol| {
            protocol.error.load(Ordering::Acquire)
                || protocol.phase.load(Ordering::Acquire) != 6
                || protocol.dropped_items.load(Ordering::Acquire) != 175
                || protocol.new_items.load(Ordering::Acquire) != 192
                || !protocol.generations_ok.load(Ordering::Acquire)
        }) {
            return Err(std::io::Error::other("audio.corte_nativo_incompleto").into());
        }
        let no_zero = counters.no_zero.load(Ordering::Acquire);
        let greatest = f32::from_bits(counters.maximum_bits.load(Ordering::Acquire));
        assert!(!counters.unacceptable.load(Ordering::Acquire));
        check_sound(test_cutoff, no_zero, greatest);
        let reservations = counters
            .measurement
            .reservations_rust
            .load(Ordering::Acquire);
        if cycle == 1 {
            assert!(reservations > 0);
        } else {
            assert_eq!(reservations, 0);
        }
        if test_cutoff {
            check_measured_cut(&counters, cycle, no_zero);
        }
        println!("canal comprobado ciclo {cycle} no_cero {no_zero} maximo {greatest}");
        println!("reservas ciclo {cycle} rust {reservations} callbacks_completos 2");
        println!(
            "salida cerrada ciclo {cycle} callbacks {callbacks_closed} procesadas {processed_items} muestras {}",
            counters.samples.load(Ordering::Acquire)
        );
        std::io::stdout().flush()?;
        Ok(())
    }

    #[cfg(test)]
    mod test_suite {
        use super::*;

        // Send these samples through the receiver, and tell whether it takes them as good.
        fn accepts(samples: &[f32]) -> bool {
            let (control, mut producer, processor) = create_stream_audio::<64>(32).unwrap();
            let mark = control.current_item().unwrap();
            producer.prepare_generation(&mark).unwrap();
            assert_eq!(producer.author(samples).unwrap(), samples.len());
            let counters = Arc::new(Counters::default());
            let mut receiver = ReceiverMeasured {
                processor,
                counters: Arc::clone(&counters),
                protocol_cutoff: None,
                thread_control: thread::current().id(),
                measurement: MeasurementCallback::default(),
                cycle: 2,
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
                let (control, mut producer, processor) = create_stream_audio::<64>(32).unwrap();
                let mark = control.current_item().unwrap();
                producer.prepare_generation(&mark).unwrap();
                producer.author(&[0.0625; 64]).unwrap();
                let counters = Arc::new(Counters::default());
                let protocol = Arc::new(ProtocolCutoff::default());
                let mut receiver = ReceiverMeasured {
                    processor,
                    counters: Arc::clone(&counters),
                    protocol_cutoff: Some(Arc::clone(&protocol)),
                    thread_control: thread::current().id(),
                    measurement: MeasurementCallback::default(),
                    cycle,
                };
                let mut output = [0.0; 256];
                let mut process = || ProcessAudio::execute_processing(&mut receiver, &mut output);
                for _ in 0..5 {
                    process();
                }
                producer.author(&[0.0625; 128]).unwrap();
                let new = control.cut_off().unwrap();
                protocol.phase.store(2, Ordering::Release);
                process();
                producer.prepare_generation(&new).unwrap();
                producer.author(&[0.03125; 192]).unwrap();
                protocol.phase.store(4, Ordering::Release);
                process();
                assert!(!protocol.error.load(Ordering::Acquire));
                assert_eq!(counters.measured_blocks.load(Ordering::Acquire), 2);
                let of_cut = counters.reservations_of_cut.load(Ordering::Acquire);
                assert_eq!(of_cut, if cycle == 1 { 2 } else { 0 });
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
