//! Checks the opt-in for awake callbacks and the default inactivity.

#[cfg(target_os = "linux")]
#[path = "support/callback_measurement.rs"]
mod callback_measurement;

#[cfg(target_os = "linux")]
mod linux {
    use std::error::Error;
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::thread::{self, ThreadId};
    use std::time::{Duration, Instant};

    use super::callback_measurement::{MeasurementCallback, ResultMeasurement};
    use domain::{PolicyOutputAwake, SourceEnergy};
    use ffi_linux::AllocatorCounter;
    use ffi_pipewire::{
        ConfigurationOutput, ErrorStream, LibraryPipewire, ProcessAudio, StateOutput, StreamOutput,
    };

    #[global_allocator]
    static ALLOCATOR: AllocatorCounter = AllocatorCounter;

    // How many callbacks came in each second, in memory that is reserved before the first one.
    struct Seconds {
        begun: Instant,
        counts: Box<[AtomicU64]>,
    }

    impl Default for Seconds {
        fn default() -> Self {
            Self {
                begun: Instant::now(),
                counts: (0..256).map(|_| AtomicU64::new(0)).collect(),
            }
        }
    }

    impl Seconds {
        fn note(&self) {
            let second = usize::try_from(self.begun.elapsed().as_secs());
            if let Some(count) = second.ok().and_then(|second| self.counts.get(second)) {
                count.fetch_add(1, Ordering::Relaxed);
            }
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
        callbacks: AtomicU64,
        samples: AtomicU64,
        destroyed: AtomicU64,
        destructor_other_thread: AtomicBool,
        measurement: ResultMeasurement,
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
                .before_of_process(&self.counters.measurement, self.positive);
            self.counters
                .samples
                .fetch_add(output_result.len() as u64, Ordering::Relaxed);
            self.counters.seconds.note();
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
        let energy_observed = infrastructure_system::read_source_energy()?;
        let object_name = match energy_observed {
            SourceEnergy::External => "externa",
            SourceEnergy::Battery => "bateria",
            SourceEnergy::Unrecognized => "desconocida",
        };
        println!("energia sistema observada {object_name}");
        let consumption = std::env::var("BLINDTEXT_MEDIR_CONSUMO").is_ok_and(|v| v == "1");
        let battery = std::env::var("BLINDTEXT_PROBAR_BATERIA").is_ok_and(|v| v == "1");
        if battery && consumption {
            return Err(std::io::Error::other("audio.bateria_y_consumo_excluyentes").into());
        }
        let actives = read_order(
            consumption,
            std::env::var("BLINDTEXT_ORDEN_CONSUMO").ok().as_deref(),
        )?;
        let library = LibraryPipewire::load_data()?;
        for cycle in 1..=2 {
            check_cycle(
                library,
                cycle,
                actives[usize::from(cycle - 1)],
                consumption,
                battery,
            )?;
        }
        println!(
            "salida nula comprobada ciclos 2; reservas rust medidas, sin latencia ni malloc c"
        );
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    fn check_cycle(
        library: LibraryPipewire,
        cycle: u8,
        active: bool,
        consumption: bool,
        battery: bool,
    ) -> Result<(), Box<dyn Error>> {
        let counters = Arc::new(Counters::default());
        let gate = prepare_gates(cycle)?;
        let receiver = Recipient {
            counters: Arc::clone(&counters),
            thread_control: thread::current().id(),
            positive: cycle == 1,
            measurement: MeasurementCallback::default(),
        };
        let config = ConfigurationOutput::new(48_000, 128 * u32::from(cycle), 4096)?
            .with_maintain_awake(active);
        let mut audio_stream = StreamOutput::new(&library, config, receiver)?;
        println!("salida preparada pid {} ciclo {cycle}", std::process::id());
        std::io::stdout().flush()?;

        wait_link_and_callbacks(&gate.hyperlink, &counters)?;
        if std::env::var("BLINDTEXT_MEDIR_TIEMPO").is_ok_and(|v| v == "1") {
            let mut previous = None;
            for item_index in 1..=5 {
                let time_elapsed = audio_stream.time_elapsed()?;
                if time_elapsed.now <= 0
                    || time_elapsed.rate_num == 0
                    || time_elapsed.rate_denom == 0
                    || previous.is_some_and(|t| time_elapsed.now < t)
                {
                    return Err(std::io::Error::other("audio.tiempo_nativo_invalido").into());
                }
                previous = Some(time_elapsed.now);
                println!(
                    "tiempo nativo ciclo {cycle} indice {item_index} now {} num {} denom {} ticks {} delay {} queued {} buffered {} queued_buffers {} avail_buffers {} size {}",
                    time_elapsed.now,
                    time_elapsed.rate_num,
                    time_elapsed.rate_denom,
                    time_elapsed.ticks,
                    time_elapsed.delay,
                    time_elapsed.queued,
                    time_elapsed.buffered,
                    time_elapsed.queued_buffers,
                    time_elapsed.avail_buffers,
                    time_elapsed.size
                );
                std::io::stdout().flush()?;
                thread::sleep(Duration::from_millis(10));
            }
        }
        println!("despierta quitar enlaces ciclo {cycle}");
        std::io::stdout().flush()?;
        wait_gate(&gate.unlinked)?;
        let (panes, increment) = measure_windows(&audio_stream, cycle, active)?;
        println!(
            "despierta nativa comprobada ciclo {cycle} activa {} ventanas {panes} incremento {increment}",
            u8::from(active)
        );
        std::io::stdout().flush()?;

        if consumption {
            check_consumption(&audio_stream, &counters.seconds, cycle, active)?;
        }

        if battery {
            check_policy_battery(&mut audio_stream, cycle)?;
        }

        let processed_items = audio_stream.processed_items();
        audio_stream.shut()?;
        audio_stream.shut()?;
        let callbacks_closed = counters.callbacks.load(Ordering::Acquire);
        thread::sleep(Duration::from_millis(20));
        if counters.callbacks.load(Ordering::Acquire) != callbacks_closed {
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
        if (cycle == 1 && reservations == 0) || (cycle == 2 && reservations != 0) {
            return Err(std::io::Error::other("audio.reservas_rust_inesperadas").into());
        }
        println!("reservas ciclo {cycle} rust {reservations} callbacks_completos 2");
        println!(
            "salida cerrada ciclo {cycle} callbacks {callbacks_closed} procesadas {processed_items} muestras {}",
            counters.samples.load(Ordering::Acquire)
        );
        std::io::stdout().flush()?;
        Ok(())
    }

    // Wait for the control to measure, and check that the output kept doing what was measured.
    fn check_consumption(
        audio_stream: &StreamOutput<Recipient>,
        seconds: &Seconds,
        cycle: u8,
        active: bool,
    ) -> Result<(), Box<dyn Error>> {
        let before = audio_stream.processed_items();
        // The control waits on the pipe: it adds no periodic wakeups to the measurement.
        println!("consumo listo ciclo {cycle} activa {}", u8::from(active));
        std::io::stdout().flush()?;
        let mut response = String::new();
        std::io::stdin().read_line(&mut response)?;
        let told = seconds.begun.elapsed();
        let [from, to] = read_interval(&response, cycle)
            .ok_or_else(|| std::io::Error::other("audio.confirmacion_consumo_invalida"))?
            .map(|ago| told.saturating_sub(ago));
        // what moved before and after says nothing of the interval itself
        if !seconds.kept(active, from, to) {
            return Err(std::io::Error::other("audio.consumo_medido_en_otro_estado").into());
        }
        check_state(audio_stream)?;
        let at_end = audio_stream.processed_items();
        // an output that stopped during the interval does not advance after it either
        thread::sleep(Duration::from_millis(100));
        check_state(audio_stream)?;
        if !consumption_held(active, [before, at_end, audio_stream.processed_items()]) {
            return Err(std::io::Error::other("audio.consumo_medido_en_otro_estado").into());
        }
        Ok(())
    }

    // How long ago the measured interval began and ended, which the control tells with its confirmation.
    fn read_interval(response: &str, cycle: u8) -> Option<[Duration; 2]> {
        let times = response.strip_prefix(&format!("consumo-finalizado-{cycle} "))?;
        let (from, to) = times.strip_suffix('\n')?.split_once(' ')?;
        let [from, to] = [from, to].map(|time| time.parse().ok().map(Duration::from_nanos));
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

    fn measure_windows(
        audio_stream: &StreamOutput<Recipient>,
        cycle: u8,
        active: bool,
    ) -> Result<(u8, u64), Box<dyn Error>> {
        if !active {
            let upper_bound = Instant::now() + Duration::from_secs(2);
            let mut steady_state = 0;
            let mut previous = audio_stream.processed_items();
            while Instant::now() < upper_bound && steady_state < 3 {
                thread::sleep(Duration::from_millis(100));
                check_state(audio_stream)?;
                let current_item = audio_stream.processed_items();
                if current_item == previous {
                    steady_state += 1;
                } else {
                    steady_state = 0;
                    previous = current_item;
                }
            }
            if steady_state < 3 {
                return Err(std::io::Error::other("audio.salida_no_se_estabilizo").into());
            }
        }
        let base = audio_stream.processed_items();
        let mut increment_total = 0;
        for item_index in 1..=5 {
            let startup_state = Instant::now();
            thread::sleep(Duration::from_millis(100));
            check_state(audio_stream)?;
            let currently = audio_stream.processed_items();
            let increment = currently.saturating_sub(increment_total + base);
            if active && increment == 0 {
                return Err(std::io::Error::other("audio.salida_activa_sin_avance").into());
            }
            if !active && currently != base + increment_total {
                return Err(std::io::Error::other("audio.salida_inactiva_con_avance").into());
            }
            println!(
                "despierta ventana ciclo {cycle} indice {item_index} transcurrido_ns {} incremento {increment}",
                startup_state.elapsed().as_nanos()
            );
            increment_total = currently.saturating_sub(base);
        }
        Ok((5, increment_total))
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

    fn check_policy_battery(
        audio_stream: &mut StreamOutput<Recipient>,
        cycle: u8,
    ) -> Result<(), Box<dyn Error>> {
        let policy = PolicyOutputAwake::PluggedIn;
        let source_items = if cycle == 1 {
            [SourceEnergy::Battery, SourceEnergy::External]
        } else {
            [SourceEnergy::External, SourceEnergy::Battery]
        };
        let runtime = PathBuf::from(std::env::var("XDG_RUNTIME_DIR")?);
        for (item_index, source_object) in source_items.into_iter().enumerate() {
            let step = item_index + 1;
            let active = policy.maintain_awake(source_object);
            let gate = runtime.join(format!("bateria-propiedad-{cycle}-{step}"));
            if gate.exists() {
                return Err(std::io::Error::other("audio.gate_bateria_preexistente").into());
            }
            change_awake(audio_stream, active)?;
            println!(
                "bateria cambio solicitado ciclo {cycle} paso {step} activa {}",
                u8::from(active)
            );
            std::io::stdout().flush()?;
            wait_gate(&gate)?;
            let (panes, increment) = measure_windows(audio_stream, cycle, active)?;
            println!(
                "bateria nativa comprobada ciclo {cycle} paso {step} activa {} ventanas {panes} incremento {increment}",
                u8::from(active)
            );
            std::io::stdout().flush()?;
        }
        Ok(())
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
            assert_eq!(
                times,
                Some([Duration::from_secs(20), Duration::from_nanos(5)])
            );
            for other in [
                "consumo-finalizado-2\n",
                "consumo-finalizado-1 1 0\n",
                "2 1 0",
            ] {
                assert_eq!(read_interval(other, 2), None);
            }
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

    fn check_state(audio_stream: &StreamOutput<Recipient>) -> Result<(), Box<dyn Error>> {
        if matches!(
            audio_stream.current_status(),
            StateOutput::Error | StateOutput::ClosedItem
        ) {
            return Err(std::io::Error::other("audio.flujo_despierto_detenido").into());
        }
        Ok(())
    }

    struct Gates {
        hyperlink: PathBuf,
        unlinked: PathBuf,
    }

    fn prepare_gates(cycle: u8) -> Result<Gates, Box<dyn Error>> {
        let runtime = PathBuf::from(std::env::var("XDG_RUNTIME_DIR")?);
        let private = runtime
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("blindtext-sesion-audio."));
        if !runtime.is_absolute()
            || !runtime.is_dir()
            || runtime.file_name().is_none_or(|n| n != "runtime")
            || !private
        {
            return Err(std::io::Error::other("audio.runtime_no_privado").into());
        }
        let gates = Gates {
            hyperlink: runtime.join(format!("salida-enlazada-{cycle}")),
            unlinked: runtime.join(format!("salida-desenlazada-{cycle}")),
        };
        if gates.hyperlink.exists() || gates.unlinked.exists() {
            return Err(std::io::Error::other("audio.gate_preexistente").into());
        }
        Ok(gates)
    }

    fn wait_link_and_callbacks(
        gate: &std::path::Path,
        counters: &Counters,
    ) -> Result<(), Box<dyn Error>> {
        let upper_bound = Instant::now() + Duration::from_secs(10);
        loop {
            if gate.is_file() {
                counters.enabled.store(true, Ordering::Release);
            }
            if gate.is_file()
                && counters.callbacks.load(Ordering::Acquire) >= 4
                && counters
                    .measurement
                    .measurement_finished
                    .load(Ordering::Acquire)
            {
                return Ok(());
            }
            if Instant::now() >= upper_bound {
                return Err(std::io::Error::other("audio.enlace_o_callbacks_sin_progreso").into());
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn wait_gate(gate: &std::path::Path) -> Result<(), Box<dyn Error>> {
        let upper_bound = Instant::now() + Duration::from_secs(10);
        while !gate.is_file() {
            if Instant::now() >= upper_bound {
                return Err(std::io::Error::other("audio.gate_desenlace_vencido").into());
            }
            thread::sleep(Duration::from_millis(10));
        }
        Ok(())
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
