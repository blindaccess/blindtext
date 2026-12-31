//! Externally controlled fixture to observe the default tracking.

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
        Life, Outcome, check_running, close_output, failure, require, say, until,
    };
    use ffi_linux::AllocatorCounter;
    use ffi_pipewire::{ConfigurationOutput, LibraryPipewire, ProcessAudio, StreamOutput};
    use std::env::VarError;
    use std::io::{BufRead, Read};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::thread::{self, ThreadId};
    use std::time::{Duration, Instant};

    #[global_allocator]
    static ALLOCATOR: AllocatorCounter = AllocatorCounter;

    const PHASES: [(f32, f32); 4] = [(0.0625, 0.125), (0.25, 0.375), (0.5, 0.625), (0.75, 0.875)];

    fn amplitudes(left: f32, right: f32) -> u64 {
        u64::from(left.to_bits()) | (u64::from(right.to_bits()) << 32)
    }

    struct Counters {
        amplitudes: AtomicU64,
        measure: AtomicBool,
        per_phase: [AtomicU64; 4],
        life: Life,
    }

    impl Default for Counters {
        fn default() -> Self {
            Self {
                amplitudes: AtomicU64::new(amplitudes(PHASES[0].0, PHASES[0].1)),
                measure: AtomicBool::new(false),
                per_phase: std::array::from_fn(|_| AtomicU64::new(0)),
                life: Life::default(),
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
                *frame_state = [left, right];
            }
            if self.counters.measure.load(Ordering::Acquire) {
                _guard_measurement = self
                    .measurement
                    .before_of_process(&self.counters.life.measurement, self.positive);
                for (&(left, right), count) in PHASES.iter().zip(&self.counters.per_phase) {
                    if input_value == amplitudes(left, right) {
                        count.fetch_add(1, Ordering::Release);
                    }
                }
            }
            self.counters.life.note_callback();
        }
    }

    impl Drop for Recipient {
        fn drop(&mut self) {
            self.counters.life.note_drop(self.thread_control);
        }
    }

    fn read_positive() -> Result<bool, std::io::Error> {
        match std::env::var("BLINDTEXT_SEGUIMIENTO_POSITIVO").as_deref() {
            Err(VarError::NotPresent) | Ok("0") => Ok(false),
            Ok("1") => Ok(true),
            _ => Err(failure("audio.positivo_invalido")),
        }
    }

    pub fn execute() -> Outcome {
        let positive = read_positive()?;
        let library = LibraryPipewire::load_data()?;
        let counters = Arc::new(Counters::default());
        let receiver = Recipient {
            counters: Arc::clone(&counters),
            thread_control: thread::current().id(),
            positive,
            measurement: MeasurementCallback::default(),
        };
        let config = ConfigurationOutput::stereo(48_000, 128, 4096)?;
        let stream = StreamOutput::new(&library, config, receiver)?;
        say(&format!("preparada pid {}", std::process::id()))?;
        follow_orders(&stream, &counters)?;
        let callbacks = close_output(stream, &counters.life)?.callbacks;
        let reservations = counters.life.reservations(positive)?;
        Ok(say(&format!(
            "cerrada callbacks {callbacks} rust {reservations} positivo {} callbacks_completos 2",
            u8::from(positive)
        ))?)
    }

    /// Each order of the script begins a phase, until the one that closes.
    fn follow_orders(stream: &StreamOutput<Recipient>, counters: &Counters) -> Outcome {
        let mut input = std::io::stdin().lock();
        for (index, (left, right)) in PHASES.into_iter().enumerate() {
            let phase = index + 1;
            read_order(&mut input, &format!("fase{phase}\n"))?;
            check_running(stream)?;
            let value = amplitudes(left, right);
            counters.amplitudes.store(value, Ordering::Release);
            counters.measure.store(true, Ordering::Release);
            wait_phase(stream, counters, index)?;
            say(&format!(
                "fase {phase} callbacks {} total {}",
                counters.per_phase[index].load(Ordering::Acquire),
                counters.life.callbacks()
            ))?;
        }
        read_order(&mut input, "cerrar\n")
    }

    fn read_order(input: &mut impl BufRead, expected: &str) -> Outcome {
        let mut line = String::new();
        input.take(32).read_line(&mut line)?;
        Ok(require(line == expected, "audio.orden_invalida")?)
    }

    /// Four callbacks of the phase, and in the first one the end of the measurement.
    fn wait_phase(stream: &StreamOutput<Recipient>, counters: &Counters, index: usize) -> Outcome {
        let limit = Instant::now() + Duration::from_secs(10);
        let pause = Duration::from_millis(10);
        until(limit, pause, "audio.fase_sin_progreso", || {
            check_running(stream)?;
            let has_begun = counters.per_phase[index].load(Ordering::Acquire) >= 4;
            let is_measured = index != 0 || counters.life.is_measured();
            Ok((has_begun && is_measured).then_some(()))
        })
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
