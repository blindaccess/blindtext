//! Recoverable owner fixture; the driver controls external server and sink.
#[cfg(target_os = "linux")]
mod linux {
    use std::error::Error;
    use std::io::{BufRead, Read, Write};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::thread::{self, ThreadId};
    use std::time::{Duration, Instant};

    use application_layer::AudioOutput;
    use ffi_pipewire::{ConfigurationOutput, LibraryPipewire, ProcessAudio};
    use infrastructure_audio::{
        ChannelMix, ControlAudio, ErrorProcessorMix, ErrorStreamAudio, ProcessorMix, ProducerAudio,
        create_stream_audio,
    };
    use infrastructure_audio::{OutputRecoverable, PolicyRecovery, StateRecovery};

    // Half of each phase is played, so the other half waits when the server goes, however late.
    const FRAMES_PLAYED: u64 = 8_192;
    // The amplitudes of the voice and of the sounds in each phase.
    const PHASES: [(f32, f32); 3] = [(0.0625, 0.125), (0.25, 0.375), (0.5, 0.625)];

    #[derive(Default)]
    struct Counters {
        enabled: AtomicBool,
        callbacks: AtomicU64,
        copied_speech: AtomicU64,
        copied_sounds: AtomicU64,
        frames_silence: AtomicU64,
        restorations: AtomicU64,
        dropped_items: AtomicU64,
        error_dsp: AtomicBool,
        destructions: AtomicU64,
        destructor_other_thread: AtomicBool,
        frames_taken: AtomicU64,
        empty_losses: AtomicU64,
    }

    impl Counters {
        // Let the new phase be consumed, from its first frame.
        fn start_phase(&self) {
            self.frames_taken.store(0, Ordering::Relaxed);
            self.enabled.store(true, Ordering::Release);
        }

        // A failed callback, or a lost server with nothing left to drop.
        fn failed(&self) -> bool {
            self.error_dsp.load(Ordering::Acquire) || self.empty_losses.load(Ordering::Acquire) > 0
        }
    }

    struct Recipient {
        mix: ProcessorMix<64>,
        counters: Arc<Counters>,
        thread_control: ThreadId,
    }

    impl ProcessAudio for Recipient {
        fn channels(&self) -> u8 {
            2
        }

        fn maximum_frames(&self) -> usize {
            self.mix.maximum_frames()
        }

        fn counter_errors_callback(&self) -> Option<Arc<AtomicU64>> {
            self.mix.counter_errors_callback()
        }

        fn execute_processing(&mut self, output_result: &mut [f32]) {
            let held = self.counters.frames_taken.load(Ordering::Relaxed) >= FRAMES_PLAYED;
            if held || !self.counters.enabled.load(Ordering::Acquire) {
                output_result.fill(0.0);
                self.counters.callbacks.fetch_add(1, Ordering::Release);
                return;
            }
            let frames = output_result.len() as u64 / 2;
            self.counters
                .frames_taken
                .fetch_add(frames, Ordering::Relaxed);
            match self.mix.process_callback(output_result) {
                Some(summary) => {
                    self.counters
                        .copied_speech
                        .fetch_add(summary.voice.copied_items as u64, Ordering::Relaxed);
                    self.counters
                        .copied_sounds
                        .fetch_add(summary.sounds.copied_items as u64, Ordering::Relaxed);
                    if summary.voice.disconnected || summary.sounds.disconnected {
                        self.counters.error_dsp.store(true, Ordering::Release);
                    }
                }
                None => self.counters.error_dsp.store(true, Ordering::Release),
            }
            let silences = output_result
                .as_chunks::<2>()
                .0
                .iter()
                .filter(|couple| couple[0] == 0.0 && couple[1] == 0.0)
                .count();
            self.counters
                .frames_silence
                .fetch_add(silences as u64, Ordering::Relaxed);
            self.counters.callbacks.fetch_add(1, Ordering::Release);
        }
    }

    impl Drop for Recipient {
        fn drop(&mut self) {
            self.counters.destructor_other_thread.store(
                thread::current().id() != self.thread_control,
                Ordering::Release,
            );
            self.counters.destructions.fetch_add(1, Ordering::Release);
        }
    }

    fn to_the_lose(receiver: &mut Recipient) {
        receiver.counters.enabled.store(false, Ordering::Release);
        match receiver.mix.discard_for_reconnection() {
            Ok(dropped_items) => {
                // counted for each loss: what one dropped says nothing about the next
                let empty = u64::from(dropped_items == 0);
                receiver
                    .counters
                    .empty_losses
                    .fetch_add(empty, Ordering::Release);
                receiver
                    .counters
                    .dropped_items
                    .fetch_add(dropped_items as u64, Ordering::Relaxed);
            }
            Err(_) => receiver.counters.error_dsp.store(true, Ordering::Release),
        }
        receiver
            .counters
            .restorations
            .fetch_add(1, Ordering::Release);
    }

    struct SourceState {
        control: ControlAudio,
        producer: ProducerAudio<64>,
    }

    impl SourceState {
        fn author(&mut self, amplitude: f32, check_stale_item: bool) -> Result<(), Box<dyn Error>> {
            if check_stale_item
                && !matches!(
                    self.producer.author(&[amplitude]),
                    Err(ErrorStreamAudio::GenerationObsolete)
                )
            {
                return Err(std::io::Error::other("audio.generacion_anterior_vigente").into());
            }
            let mark = self
                .control
                .current_item()
                .ok_or_else(|| std::io::Error::other("audio.generacion_agotada"))?;
            self.producer.prepare_generation(&mark)?;
            let samples = vec![amplitude; 16_384];
            if self.producer.author(&samples)? != samples.len() {
                return Err(std::io::Error::other("audio.cola_sin_capacidad").into());
            }
            Ok(())
        }
    }

    // The words that the control reads, whatever the names of the states are here.
    const fn label_of(state: StateRecovery) -> &'static str {
        match state {
            StateRecovery::Waiting => "Esperando",
            StateRecovery::Connecting => "Conectando",
            StateRecovery::AvailableStatus => "Disponible",
            StateRecovery::Terminal => "Terminal",
        }
    }

    // The control of the test accepts these words and no others.
    #[cfg(test)]
    #[test]
    fn the_control_knows_every_state() {
        let control = include_str!("../../../scripts/pipewire-recovery-tests.py");
        let states = [
            StateRecovery::Waiting,
            StateRecovery::Connecting,
            StateRecovery::AvailableStatus,
            StateRecovery::Terminal,
        ];
        let expected = format!("sondeo estado ({})", states.map(label_of).join("|"));
        assert!(control.contains(&expected));
    }

    /// The output and its sources, as the orders of the script move them.
    struct Session {
        output: OutputRecoverable<Recipient>,
        voice: SourceState,
        sounds: SourceState,
        counters: Arc<Counters>,
        phase_next: usize,
        resets_previous: u64,
    }

    impl Session {
        /// Obeys the script until it closes.
        fn follow_orders(&mut self) -> Result<(), Box<dyn Error>> {
            let mut input = std::io::stdin().lock();
            loop {
                let mut line = String::new();
                input.by_ref().take(32).read_line(&mut line)?;
                match line.as_str() {
                    "sondear\n" => self.poll(),
                    "cerrar\n" => return Ok(()),
                    other => self.start_phase(read_phase(other)?)?,
                }
                if self.counters.error_dsp.load(Ordering::Acquire) {
                    return Err(std::io::Error::other("audio.error_dsp").into());
                }
                std::io::stdout().flush()?;
            }
        }

        /// Moves the recovery one step and tells its state.
        fn poll(&mut self) {
            let update = self.output.refresh_configuration(Instant::now());
            let error = update
                .error
                .as_ref()
                .map_or("ninguno".to_owned(), ToString::to_string);
            println!(
                "sondeo estado {} error {error} resets {} callbacks {}",
                label_of(update.current_status),
                self.counters.restorations.load(Ordering::Acquire),
                self.counters.callbacks.load(Ordering::Acquire)
            );
        }

        /// Fills both sources with the amplitudes of the phase. After a loss, what was prepared
        /// before is obsolete.
        fn start_phase(&mut self, phase: usize) -> Result<(), Box<dyn Error>> {
            let is_available = self.output.current_status() == StateRecovery::AvailableStatus;
            if phase != self.phase_next || !is_available {
                let code = "audio.fase_fuera_de_orden_o_no_disponible";
                return Err(std::io::Error::other(code).into());
            }
            let resets = self.counters.restorations.load(Ordering::Acquire);
            let is_stale = phase > 1 && resets > self.resets_previous;
            let (left, right) = PHASES[phase - 1];
            self.counters.enabled.store(false, Ordering::Release);
            self.voice.author(left, is_stale)?;
            self.sounds.author(right, is_stale)?;
            self.counters.start_phase();
            self.resets_previous = resets;
            self.phase_next += 1;
            println!(
                "fase {phase} muestras 16384 obsoletas {} resets {resets}",
                u8::from(is_stale)
            );
            Ok(())
        }
    }

    fn read_phase(order: &str) -> Result<usize, std::io::Error> {
        match order {
            "fase1\n" => Ok(1),
            "fase2\n" => Ok(2),
            "fase3\n" => Ok(3),
            _ => Err(std::io::Error::other("audio.orden_invalida")),
        }
    }

    /// How often and how long the output tries to come back.
    fn read_policy() -> Result<PolicyRecovery, Box<dyn Error>> {
        let greatest = match std::env::var("BLINDTEXT_RECUPERACION_MAX_INTENTOS") {
            Err(std::env::VarError::NotPresent) => 300,
            value => value?.parse::<u32>()?,
        };
        if !(1..=300).contains(&greatest) {
            return Err(std::io::Error::other("audio.maximo_intentos_invalido").into());
        }
        Ok(PolicyRecovery::new(
            Duration::from_millis(250),
            Duration::from_secs(120),
            Duration::from_secs(5),
            greatest,
        )?)
    }

    /// An output that has not connected yet, and its two sources without samples.
    fn prepare() -> Result<Session, Box<dyn Error>> {
        let library = LibraryPipewire::load_data()?;
        let (control_speech, producer_speech, voice) = create_stream_audio::<64>(4096)?;
        let (control_sounds, producer_sounds, sounds) = create_stream_audio::<64>(4096)?;
        let of_voice = ChannelMix::new(1.0, -1.0).map_err(ErrorProcessorMix::from)?;
        let of_sounds = ChannelMix::new(1.0, 1.0).map_err(ErrorProcessorMix::from)?;
        let counters = Arc::new(Counters::default());
        let receiver = Recipient {
            mix: ProcessorMix::new_stereo(voice, sounds, 4096, of_voice, of_sounds)?,
            counters: Arc::clone(&counters),
            thread_control: thread::current().id(),
        };
        let config = ConfigurationOutput::stereo(48_000, 128, 4096)?;
        let policy = read_policy()?;
        Ok(Session {
            output: OutputRecoverable::new(library, config, policy, receiver, to_the_lose),
            voice: SourceState {
                control: control_speech,
                producer: producer_speech,
            },
            sounds: SourceState {
                control: control_sounds,
                producer: producer_sounds,
            },
            counters,
            phase_next: 1,
            resets_previous: 0,
        })
    }

    pub fn execute() -> Result<(), Box<dyn Error>> {
        let mut session = prepare()?;
        println!("preparada pid {}", std::process::id());
        std::io::stdout().flush()?;
        session.follow_orders()?;
        let counters = session.counters;
        close(session.output, &counters)?;
        println!(
            "cerrada resets {} callbacks {} voz {} sonidos {} silencios {} descartadas {} error_dsp 0 destrucciones 1",
            counters.restorations.load(Ordering::Acquire),
            counters.callbacks.load(Ordering::Acquire),
            counters.copied_speech.load(Ordering::Acquire),
            counters.copied_sounds.load(Ordering::Acquire),
            counters.frames_silence.load(Ordering::Acquire),
            counters.dropped_items.load(Ordering::Acquire)
        );
        std::io::stdout().flush()?;
        Ok(())
    }

    /// The output gives back its own processor, once, and no callback comes after it.
    fn close(
        mut output: OutputRecoverable<Recipient>,
        counters: &Arc<Counters>,
    ) -> Result<(), Box<dyn Error>> {
        let receiver = output
            .close_and_recover()?
            .ok_or_else(|| std::io::Error::other("audio.procesador_no_recuperado"))?;
        let is_own = Arc::ptr_eq(&receiver.counters, counters);
        if !is_own || output.close_and_recover()?.is_some() {
            return Err(std::io::Error::other("audio.identidad_o_cierre_invalido").into());
        }
        let callbacks = counters.callbacks.load(Ordering::Acquire);
        thread::sleep(Duration::from_millis(20));
        if counters.callbacks.load(Ordering::Acquire) != callbacks {
            return Err(std::io::Error::other("audio.callback_despues_del_cierre").into());
        }
        drop(receiver);
        let destroyed_here = counters.destructions.load(Ordering::Acquire) == 1
            && !counters.destructor_other_thread.load(Ordering::Acquire);
        if !destroyed_here || counters.failed() {
            return Err(std::io::Error::other("audio.destruccion_o_dsp_invalido").into());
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
    Err("audio.requiere_linux".into())
}
