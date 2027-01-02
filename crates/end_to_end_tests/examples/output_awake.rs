//! Checks the opt-in for awake callbacks and the default inactivity.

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
        Life, Outcome, check_running, close_output, new_gate, open_output, private_runtime,
        require, run_cycles, say, until,
    };
    use domain::{PolicyOutputAwake, SourceEnergy};
    use ffi_linux::AllocatorCounter;
    use ffi_pipewire::{
        ConfigurationOutput, ErrorStream, LibraryPipewire, ProcessAudio, StreamOutput,
    };
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::thread::{self, ThreadId};
    use std::time::{Duration, Instant};

    const WINDOWS: u8 = 5;
    const WINDOW: Duration = Duration::from_millis(100);

    #[global_allocator]
    static ALLOCATOR: AllocatorCounter = AllocatorCounter;

    // How many callbacks came in each second, in memory that is reserved before the first one.
    struct Seconds {
        /// In the monotonic clock of the system, which the control reads too.
        begun_ns: u64,
        counts: Box<[AtomicU64]>,
    }

    impl Default for Seconds {
        fn default() -> Self {
            Self {
                begun_ns: monotonic_ns(),
                counts: (0..256).map(|_| AtomicU64::new(0)).collect(),
            }
        }
    }

    impl Seconds {
        fn note(&self) {
            let elapsed = Duration::from_nanos(monotonic_ns().saturating_sub(self.begun_ns));
            let second = usize::try_from(elapsed.as_secs());
            if let Some(count) = second.ok().and_then(|second| self.counts.get(second)) {
                count.fetch_add(1, Ordering::Relaxed);
            }
        }

        // The times since the beginning of two moments of the clock, which cannot be from before it.
        fn since_begun(&self, moments: [u64; 2]) -> Option<[Duration; 2]> {
            let [from, to] = moments.map(|moment| moment.checked_sub(self.begun_ns));
            Some([from?, to?].map(Duration::from_nanos))
        }

        // Tell whether the output kept its state in every whole second between two times.
        fn kept(&self, active: bool, from: Duration, to: Duration) -> bool {
            let first = from.as_secs() + u64::from(from.subsec_nanos() > 0);
            let seconds = usize::try_from(first)
                .ok()
                .zip(usize::try_from(to.as_secs()).ok());
            seconds
                .and_then(|(first, last)| self.counts.get(first..last))
                .filter(|counts| !counts.is_empty())
                .is_some_and(|counts| {
                    let mut counts = counts.iter();
                    counts.all(|count| (count.load(Ordering::Relaxed) > 0) == active)
                })
        }
    }

    #[derive(Default)]
    struct Counters {
        seconds: Seconds,
        enabled: AtomicBool,
        samples: AtomicU64,
        life: Life,
    }

    struct Recipient {
        counters: Arc<Counters>,
        thread_control: ThreadId,
        positive: bool,
        measurement: MeasurementCallback,
    }

    impl ProcessAudio for Recipient {
        fn execute_processing(&mut self, output_result: &mut [f32]) {
            let mut _guard_measurement = self.measurement.guard_unwind();
            output_result.fill(0.0);
            if !self.counters.enabled.load(Ordering::Acquire) {
                return;
            }
            _guard_measurement = self
                .measurement
                .before_of_process(&self.counters.life.measurement, self.positive);
            let samples = output_result.len() as u64;
            self.counters.samples.fetch_add(samples, Ordering::Relaxed);
            self.counters.seconds.note();
            self.counters.life.note_callback();
        }
    }

    impl Drop for Recipient {
        fn drop(&mut self) {
            self.counters.life.note_drop(self.thread_control);
        }
    }

    /// What is asked from the probe: whether each cycle keeps the output awake, and what more it
    /// checks.
    struct Request {
        actives: [bool; 2],
        consumption: bool,
        battery: bool,
        time: bool,
    }

    impl Request {
        fn from_environment() -> Outcome<Self> {
            let is_asked = |name| std::env::var(name).is_ok_and(|value| value == "1");
            let consumption = is_asked("BLINDTEXT_MEDIR_CONSUMO");
            let battery = is_asked("BLINDTEXT_PROBAR_BATERIA");
            let is_possible = !(battery && consumption);
            require(is_possible, "audio.bateria_y_consumo_excluyentes")?;
            let order = std::env::var("BLINDTEXT_ORDEN_CONSUMO").ok();
            Ok(Self {
                actives: read_order(consumption, order.as_deref())?,
                consumption,
                battery,
                time: is_asked("BLINDTEXT_MEDIR_TIEMPO"),
            })
        }
    }

    pub fn execute() -> Outcome {
        let observed = match infrastructure_system::read_source_energy()? {
            SourceEnergy::External => "externa",
            SourceEnergy::Battery => "bateria",
            SourceEnergy::Unrecognized => "desconocida",
        };
        println!("energia sistema observada {observed}");
        let request = Request::from_environment()?;
        run_cycles(|library, cycle| check_cycle(library, cycle, &request))
    }

    fn check_cycle(library: LibraryPipewire, cycle: u8, request: &Request) -> Outcome {
        let counters = Arc::new(Counters::default());
        let gates = Gates::new(cycle)?;
        let receiver = Recipient {
            counters: Arc::clone(&counters),
            thread_control: thread::current().id(),
            positive: cycle == 1,
            measurement: MeasurementCallback::default(),
        };
        let active = request.actives[usize::from(cycle - 1)];
        let config = ConfigurationOutput::new(48_000, 128 * u32::from(cycle), 4096)?
            .with_maintain_awake(active);
        let mut probe = Probe {
            stream: open_output(library, config, receiver, cycle)?,
            counters: Arc::clone(&counters),
            cycle,
        };
        probe.check(&gates, request, active)?;
        let closed = close_output(probe.stream, &counters.life)?;
        Ok(closed.finish(cycle, &counters.life, &counters.samples)?)
    }

    /// The files with which the script says that it linked the stream, and that it unlinked it.
    struct Gates {
        linked: PathBuf,
        unlinked: PathBuf,
    }

    impl Gates {
        fn new(cycle: u8) -> Outcome<Self> {
            let runtime = private_runtime()?;
            Ok(Self {
                linked: new_gate(&runtime, &format!("salida-enlazada-{cycle}"))?,
                unlinked: new_gate(&runtime, &format!("salida-desenlazada-{cycle}"))?,
            })
        }
    }

    /// An open output, and the cycle it belongs to.
    struct Probe {
        stream: StreamOutput<Recipient>,
        counters: Arc<Counters>,
        cycle: u8,
    }

    impl Probe {
        /// Without links, the output goes on or stops as it was asked.
        fn check(&mut self, gates: &Gates, request: &Request, active: bool) -> Outcome {
            self.wait_link_and_callbacks(&gates.linked)?;
            if request.time {
                self.check_time()?;
            }
            self.check_unlinked(&gates.unlinked, active)?;
            if request.consumption {
                self.check_consumption(active)?;
            }
            if request.battery {
                self.check_policy_battery()?;
            }
            Ok(())
        }

        fn check_unlinked(&self, unlinked: &Path, active: bool) -> Outcome {
            say(&format!("despierta quitar enlaces ciclo {}", self.cycle))?;
            wait_gate(unlinked)?;
            self.check_windows(active, "despierta nativa comprobada", "")
        }

        fn wait_link_and_callbacks(&self, linked: &Path) -> Outcome {
            let limit = Instant::now() + Duration::from_secs(10);
            let (counters, pause) = (&self.counters, Duration::from_millis(10));
            until(
                limit,
                pause,
                "audio.enlace_o_callbacks_sin_progreso",
                || {
                    let is_linked = linked.is_file();
                    if is_linked {
                        counters.enabled.store(true, Ordering::Release);
                    }
                    let is_measured = counters.life.callbacks() >= 4 && counters.life.is_measured();
                    Ok((is_linked && is_measured).then_some(()))
                },
            )
        }

        /// Five readings of the time of the stream, which never goes back.
        fn check_time(&mut self) -> Outcome {
            let mut previous = 0;
            for index in 1..=5 {
                let time = self.stream.time_elapsed()?;
                let is_valid = time.now > 0
                    && time.now >= previous
                    && time.rate_num != 0
                    && time.rate_denom != 0;
                require(is_valid, "audio.tiempo_nativo_invalido")?;
                previous = time.now;
                say(&format!(
                    "tiempo nativo ciclo {} indice {index} now {} num {} denom {} ticks {} delay {} queued {} buffered {} queued_buffers {} avail_buffers {} size {}",
                    self.cycle,
                    time.now,
                    time.rate_num,
                    time.rate_denom,
                    time.ticks,
                    time.delay,
                    time.queued,
                    time.buffered,
                    time.queued_buffers,
                    time.avail_buffers,
                    time.size
                ))?;
                thread::sleep(Duration::from_millis(10));
            }
            Ok(())
        }

        /// Waits for the control to measure, and checks that the output kept doing what was
        /// measured.
        fn check_consumption(&self, active: bool) -> Outcome {
            let (cycle, seconds) = (self.cycle, &self.counters.seconds);
            let before = self.stream.processed_items();
            // The control waits on the pipe: it adds no periodic wakeups to the measurement.
            say(&format!(
                "consumo listo ciclo {cycle} activa {}",
                u8::from(active)
            ))?;
            let mut response = String::new();
            std::io::stdin().read_line(&mut response)?;
            // however late the confirmation is read, the interval is the one that was measured
            let interval = read_interval(&response, cycle);
            let interval = interval.and_then(|moments| seconds.since_begun(moments));
            require(interval.is_some(), "audio.confirmacion_consumo_invalida")?;
            let [from, to] = interval.unwrap_or_default();
            check_running(&self.stream)?;
            let at_end = self.stream.processed_items();
            // an output that stopped during the interval does not advance after it either
            thread::sleep(WINDOW);
            check_running(&self.stream)?;
            let advance = [before, at_end, self.stream.processed_items()];
            // what moved before and after says nothing of the interval itself
            let is_held = seconds.kept(active, from, to) && consumption_held(active, advance);
            Ok(require(is_held, "audio.consumo_medido_en_otro_estado")?)
        }

        /// Checks five windows, and tells their sum with the words of each test.
        fn check_windows(&self, active: bool, what: &str, step: &str) -> Outcome {
            if !active {
                self.wait_steady()?;
            }
            let base = self.stream.processed_items();
            for index in 1..=WINDOWS {
                self.check_window(index, active)?;
            }
            let increment = self.stream.processed_items().saturating_sub(base);
            Ok(say(&format!(
                "{what} ciclo {}{step} activa {} ventanas {WINDOWS} incremento {increment}",
                self.cycle,
                u8::from(active)
            ))?)
        }

        /// An output that goes to sleep takes a moment to stop.
        fn wait_steady(&self) -> Outcome {
            let limit = Instant::now() + Duration::from_secs(2);
            let mut previous = self.stream.processed_items();
            let mut steady = 0;
            thread::sleep(WINDOW);
            until(limit, WINDOW, "audio.salida_no_se_estabilizo", || {
                check_running(&self.stream)?;
                let now = self.stream.processed_items();
                steady = if now == previous { steady + 1 } else { 0 };
                previous = now;
                Ok((steady >= 3).then_some(()))
            })
        }

        /// The output advances in the window only if it is awake.
        fn check_window(&self, index: u8, active: bool) -> Outcome {
            let start = Instant::now();
            let before = self.stream.processed_items();
            thread::sleep(WINDOW);
            check_running(&self.stream)?;
            let increment = self.stream.processed_items().saturating_sub(before);
            println!(
                "despierta ventana ciclo {} indice {index} transcurrido_ns {} incremento {increment}",
                self.cycle,
                start.elapsed().as_nanos()
            );
            let code = if active {
                "audio.salida_activa_sin_avance"
            } else {
                "audio.salida_inactiva_con_avance"
            };
            Ok(require((increment > 0) == active, code)?)
        }

        /// The output follows the source of energy, in each cycle from another one.
        fn check_policy_battery(&mut self) -> Outcome {
            let cycle = self.cycle;
            let sources = if cycle == 1 {
                [SourceEnergy::Battery, SourceEnergy::External]
            } else {
                [SourceEnergy::External, SourceEnergy::Battery]
            };
            let runtime = private_runtime()?;
            for (source, step) in sources.into_iter().zip(1..) {
                let active = PolicyOutputAwake::PluggedIn.maintain_awake(source);
                let gate = new_gate(&runtime, &format!("bateria-propiedad-{cycle}-{step}"))?;
                change_awake(&mut self.stream, active)?;
                say(&format!(
                    "bateria cambio solicitado ciclo {cycle} paso {step} activa {}",
                    u8::from(active)
                ))?;
                wait_gate(&gate)?;
                let step = format!(" paso {step}");
                self.check_windows(active, "bateria nativa comprobada", &step)?;
            }
            Ok(())
        }
    }

    fn wait_gate(gate: &Path) -> Outcome {
        let limit = Instant::now() + Duration::from_secs(10);
        let pause = Duration::from_millis(10);
        until(limit, pause, "audio.gate_desenlace_vencido", || {
            Ok(gate.is_file().then_some(()))
        })
    }

    // The nanoseconds of the monotonic clock.
    fn monotonic_ns() -> u64 {
        u64::try_from(ffi_linux::monotonic_micros() * 1_000).unwrap_or_default()
    }

    // When the measured interval began and ended, which the control tells with its confirmation.
    fn read_interval(response: &str, cycle: u8) -> Option<[u64; 2]> {
        let times = response.strip_prefix(&format!("consumo-finalizado-{cycle} "))?;
        let (from, to) = times.strip_suffix('\n')?.split_once(' ')?;
        let [from, to] = [from, to].map(|time| time.parse().ok());
        Some([from?, to?])
    }

    // An awake output advances up to after the interval, and an idle one never does.
    fn consumption_held(active: bool, [before, at_end, later]: [u64; 3]) -> bool {
        if active {
            before < at_end && at_end < later
        } else {
            before == at_end && at_end == later
        }
    }

    // The queues hold only silence, so the pause loses nothing.
    fn change_awake(
        audio_stream: &mut StreamOutput<Recipient>,
        active: bool,
    ) -> Result<(), ErrorStream> {
        audio_stream.set_active(false)?;
        audio_stream.maintain_awake(active)?;
        audio_stream.set_active(true)
    }

    fn read_order(consumption: bool, order: Option<&str>) -> Result<[bool; 2], std::io::Error> {
        match (consumption, order) {
            (_, None) | (true, Some("10")) => Ok([true, false]),
            (true, Some("01")) => Ok([false, true]),
            _ => Err(std::io::Error::other("audio.orden_consumo_invalido")),
        }
    }

    #[cfg(test)]
    mod test_suite {
        use super::{Duration, Ordering, Seconds, consumption_held, read_interval, read_order};

        // Eighty callbacks while the output warms up and ten at the end hide none of the seconds between.
        #[test]
        fn each_second_of_the_interval_keeps_its_state() {
            let seconds = Seconds::default();
            let note =
                |second: usize, count| seconds.counts[second].store(count, Ordering::Relaxed);
            note(1, 80);
            note(24, 10);
            let [from, to] = [2_500, 22_500].map(Duration::from_millis);
            assert!(!seconds.kept(true, from, to) && seconds.kept(false, from, to));
            for second in 3..22 {
                note(second, 40);
            }
            assert!(seconds.kept(true, from, to) && !seconds.kept(false, from, to));
            // an interval without a whole second proves nothing
            assert!(!seconds.kept(true, from, from));
        }

        #[test]
        fn the_control_tells_when_the_interval_was() {
            let times = read_interval("consumo-finalizado-2 20000000000 5\n", 2);
            assert_eq!(times, Some([20_000_000_000, 5]));
            for other in [
                "consumo-finalizado-2\n",
                "consumo-finalizado-1 1 0\n",
                "2 1 0",
            ] {
                assert_eq!(read_interval(other, 2), None);
            }
        }

        // Only the third second was idle, and it is in the interval whenever the confirmation is read.
        #[test]
        fn a_late_confirmation_does_not_move_the_interval() {
            let seconds = Seconds {
                begun_ns: 7_000_000_000,
                ..Seconds::default()
            };
            for second in (0..30).filter(|second| *second != 3) {
                seconds.counts[second].store(40, Ordering::Relaxed);
            }
            let moments = read_interval("consumo-finalizado-1 9500000000 29500000000\n", 1);
            let [from, to] = seconds.since_begun(moments.unwrap()).unwrap();
            assert_eq!([from, to], [2_500, 22_500].map(Duration::from_millis));
            assert!(!seconds.kept(true, from, to));
            assert_eq!(seconds.since_begun([6_999_999_999, 8_000_000_000]), None);
        }

        #[test]
        fn a_measured_output_must_keep_its_state() {
            assert!(consumption_held(true, [10, 90, 100]));
            assert!(consumption_held(false, [10, 10, 10]));
            // stopped before the interval, or during it
            assert!(!consumption_held(true, [10, 10, 10]));
            assert!(!consumption_held(true, [10, 50, 50]));
            // woke up during the interval, or after it
            assert!(!consumption_held(false, [10, 50, 50]));
            assert!(!consumption_held(false, [10, 10, 20]));
        }

        #[test]
        fn normal_order_is_preserved_and_alternation_occurs_only_on_consume() {
            assert_eq!(read_order(false, None).ok(), Some([true, false]));
            assert_eq!(read_order(true, Some("01")).ok(), Some([false, true]));
            assert_eq!(read_order(true, Some("10")).ok(), Some([true, false]));
            assert!(read_order(false, Some("01")).is_err());
            for order in ["", "11", "00", "10\n", "2"] {
                assert!(read_order(true, Some(order)).is_err());
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}

#[cfg(not(target_os = "linux"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    Err("audio.prueba_despierta_requiere_linux".into())
}
