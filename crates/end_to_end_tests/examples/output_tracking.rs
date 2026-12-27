//! Externally controlled fixture to observe the default tracking.

#[cfg(target_os = "linux")]
#[path = "support/callback_measurement.rs"]
mod callback_measurement;

#[cfg(target_os = "linux")]
mod linux {
    use std::error::Error;
    use std::io::{BufRead, Read, Write};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::thread::{self, ThreadId};
    use std::time::{Duration, Instant};

    use super::callback_measurement::{MeasurementCallback, ResultMeasurement};
    use ffi_linux::AllocatorCounter;
    use ffi_pipewire::{
        ConfigurationOutput, LibraryPipewire, ProcessAudio, StateOutput, StreamOutput,
    };

    #[global_allocator]
    static ALLOCATOR: AllocatorCounter = AllocatorCounter;

    const PHASES: [(f32, f32); 4] = [(0.0625, 0.125), (0.25, 0.375), (0.5, 0.625), (0.75, 0.875)];

    fn amplitudes(left: f32, right: f32) -> u64 {
        u64::from(left.to_bits()) | (u64::from(right.to_bits()) << 32)
    }

    struct Counters {
        amplitudes: AtomicU64,
        measure: AtomicBool,
        callbacks: AtomicU64,
        per_phase: [AtomicU64; 4],
        destroyed: AtomicU64,
        destructor_other_thread: AtomicBool,
        measurement: ResultMeasurement,
    }

    impl Default for Counters {
        fn default() -> Self {
            Self {
                amplitudes: AtomicU64::new(amplitudes(PHASES[0].0, PHASES[0].1)),
                measure: AtomicBool::new(false),
                callbacks: AtomicU64::new(0),
                per_phase: std::array::from_fn(|_| AtomicU64::new(0)),
                destroyed: AtomicU64::new(0),
                destructor_other_thread: AtomicBool::new(false),
                measurement: ResultMeasurement::default(),
            }
        }
    }

    struct Recipient {
        counters: Arc<Counters>,
        thread_control: ThreadId,
        positive: bool,
        measurement: MeasurementCallback,
    }

    impl ProcessAudio for Recipient {
        fn channels(&self) -> u8 {
            2
        }

        fn execute_processing(&mut self, output_result: &mut [f32]) {
            let mut _guard_measurement = self.measurement.guard_unwind();
            let input_value = self.counters.amplitudes.load(Ordering::Acquire);
            let [izq0, izq1, izq2, izq3, der0, der1, der2, der3] = input_value.to_le_bytes();
            let left = f32::from_bits(u32::from_le_bytes([izq0, izq1, izq2, izq3]));
            let right = f32::from_bits(u32::from_le_bytes([der0, der1, der2, der3]));
            for frame_state in output_result.as_chunks_mut::<2>().0 {
                frame_state[0] = left;
                frame_state[1] = right;
            }
            if self.counters.measure.load(Ordering::Acquire) {
                _guard_measurement = self
                    .measurement
                    .before_of_process(&self.counters.measurement, self.positive);
                for (item_index, &(left, right)) in PHASES.iter().enumerate() {
                    if input_value == amplitudes(left, right) {
                        self.counters.per_phase[item_index].fetch_add(1, Ordering::Release);
                    }
                }
            }
            self.counters.callbacks.fetch_add(1, Ordering::Release);
        }
    }

    impl Drop for Recipient {
        fn drop(&mut self) {
            self.counters.destructor_other_thread.store(
                thread::current().id() != self.thread_control,
                Ordering::Release,
            );
            self.counters.destroyed.fetch_add(1, Ordering::Release);
        }
    }

    pub fn execute() -> Result<(), Box<dyn Error>> {
        let positive = match std::env::var("BLINDTEXT_SEGUIMIENTO_POSITIVO") {
            Err(std::env::VarError::NotPresent) => false,
            Ok(input_value) if input_value == "0" => false,
            Ok(input_value) if input_value == "1" => true,
            _ => return Err(std::io::Error::other("audio.positivo_invalido").into()),
        };
        let library = LibraryPipewire::load_data()?;
        let counters = Arc::new(Counters::default());
        let receiver = Recipient {
            counters: Arc::clone(&counters),
            thread_control: thread::current().id(),
            positive,
            measurement: MeasurementCallback::default(),
        };
        let configuration = ConfigurationOutput::stereo(48_000, 128, 4096)?;
        let mut audio_stream = StreamOutput::new_item(&library, configuration, receiver)?;
        println!("preparada pid {}", std::process::id());
        std::io::stdout().flush()?;

        let stdin = std::io::stdin();
        let mut input_entry = stdin.lock();
        for (item_index, order) in ["fase1\n", "fase2\n", "fase3\n", "fase4\n"]
            .into_iter()
            .enumerate()
        {
            read_order(&mut input_entry, order)?;
            check_state(&audio_stream)?;
            let (left, right) = PHASES[item_index];
            counters
                .amplitudes
                .store(amplitudes(left, right), Ordering::Release);
            if item_index == 0 {
                counters.measure.store(true, Ordering::Release);
            }
            wait_phase(&audio_stream, &counters, item_index)?;
            println!(
                "fase {} callbacks {} total {}",
                item_index + 1,
                counters.per_phase[item_index].load(Ordering::Acquire),
                counters.callbacks.load(Ordering::Acquire)
            );
            std::io::stdout().flush()?;
        }
        read_order(&mut input_entry, "cerrar\n")?;
        check_state(&audio_stream)?;
        audio_stream.shut()?;
        let callbacks = counters.callbacks.load(Ordering::Acquire);
        thread::sleep(Duration::from_millis(20));
        if counters.callbacks.load(Ordering::Acquire) != callbacks {
            return Err(std::io::Error::other("audio.callback_despues_del_cierre").into());
        }
        drop(audio_stream);
        if counters.destroyed.load(Ordering::Acquire) != 1
            || counters.destructor_other_thread.load(Ordering::Acquire)
            || counters
                .measurement
                .error_measurement
                .load(Ordering::Acquire)
            || !counters
                .measurement
                .measurement_finished
                .load(Ordering::Acquire)
        {
            return Err(std::io::Error::other("audio.cierre_o_medicion_invalido").into());
        }
        let reservations = counters
            .measurement
            .reservations_rust
            .load(Ordering::Acquire);
        if (positive && reservations == 0) || (!positive && reservations != 0) {
            return Err(std::io::Error::other("audio.reservas_rust_inesperadas").into());
        }
        println!(
            "cerrada callbacks {callbacks} rust {reservations} positivo {} callbacks_completos 2",
            u8::from(positive)
        );
        std::io::stdout().flush()?;
        Ok(())
    }

    fn read_order(
        input_entry: &mut impl BufRead,
        expected_item: &str,
    ) -> Result<(), Box<dyn Error>> {
        let mut text_line = String::new();
        input_entry.take(32).read_line(&mut text_line)?;
        if text_line != expected_item {
            return Err(std::io::Error::other("audio.orden_invalida").into());
        }
        Ok(())
    }

    fn check_state(audio_stream: &StreamOutput<Recipient>) -> Result<(), Box<dyn Error>> {
        if matches!(
            audio_stream.current_status(),
            StateOutput::Error | StateOutput::ClosedItem
        ) {
            return Err(std::io::Error::other("audio.flujo_detenido").into());
        }
        Ok(())
    }

    fn wait_phase(
        audio_stream: &StreamOutput<Recipient>,
        counters: &Counters,
        item_index: usize,
    ) -> Result<(), Box<dyn Error>> {
        let upper_bound = Instant::now() + Duration::from_secs(10);
        loop {
            check_state(audio_stream)?;
            if counters.per_phase[item_index].load(Ordering::Acquire) >= 4
                && (item_index != 0
                    || counters
                        .measurement
                        .measurement_finished
                        .load(Ordering::Acquire))
            {
                return Ok(());
            }
            if Instant::now() >= upper_bound {
                return Err(std::io::Error::other("audio.fase_sin_progreso").into());
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}

#[cfg(not(target_os = "linux"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    Err("audio.seguimiento_requiere_linux".into())
}
