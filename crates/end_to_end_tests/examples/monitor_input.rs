//! Input worker fixture with real controls, inside a private GNOME.
#![cfg_attr(target_os = "linux", allow(clippy::result_large_err))]

#[cfg(target_os = "linux")]
#[path = "keyboard_common/mod.rs"]
mod keyboard_common;

#[cfg(target_os = "linux")]
#[path = "keyboard_common/cutoff.rs"]
mod protocol_cutoff;

#[cfg(target_os = "linux")]
#[path = "support/cancelled_voice.rs"]
mod cancelled_voice;

#[cfg(target_os = "linux")]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(target_os = "linux")]
mod linux {
    use crate::keyboard_common;
    use crate::protocol_cutoff::{Codes, EVENTS_CUTOFF, EventCutoff, require_cut};
    use application_layer::{AudioOutput, CutoffImmediate, SpeechEngine};
    use domain::{PolicyCutoffKeyboard, Priority};
    use ffi_espeak::PreparationEspeak;
    use infrastructure_audio::{
        ControlAudio, ErrorStreamAudio, ProcessorAudio, ProducerAudio, create_stream_audio,
    };
    use infrastructure_speech::{ConfigurationEspeak, ControlSpeech, ErrorControlSpeech, Espeak};
    use infrastructure_wayland::{
        ClientInput, ConfigurationMonitor, ConfigurationServiceInput, EventWithCutoff, ThreadInput,
        start_service_input,
    };
    use std::error::Error;
    use std::io;
    use std::os::fd::AsFd;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering},
    };
    use std::thread::{self, ThreadId};
    use std::time::{Duration, Instant};

    struct Trace {
        control: ThreadId,
        order: [AtomicU8; 8],
        following: AtomicUsize,
        cutoff_in_control: AtomicBool,
        drop_in_other_thread: AtomicBool,
        destroyed: AtomicUsize,
    }
    impl Trace {
        fn register_entry(&self, mark: u8) {
            if thread::current().id() == self.control {
                self.cutoff_in_control.store(true, Ordering::Release);
            }
            let item_index = self.following.fetch_add(1, Ordering::AcqRel);
            if let Some(grid_cell) = self.order.get(item_index) {
                grid_cell.store(mark, Ordering::Release);
            }
        }
        fn register_drop(&self) {
            if thread::current().id() != self.control {
                self.drop_in_other_thread.store(true, Ordering::Release);
            }
            self.destroyed.fetch_add(1, Ordering::Release);
        }
    }
    struct AudioInstrumented {
        real: ControlAudio,
        trace: Arc<Trace>,
    }
    struct SpeechInstrumented {
        real: ControlSpeech,
        trace: Arc<Trace>,
    }
    impl CutoffImmediate for AudioInstrumented {
        type Error = ErrorStreamAudio;
        fn cut_off(&self) -> Result<(), Self::Error> {
            let outcome = CutoffImmediate::cut_off(&self.real);
            self.trace.register_entry(1);
            outcome
        }
    }
    impl CutoffImmediate for SpeechInstrumented {
        type Error = ErrorControlSpeech;
        fn cut_off(&self) -> Result<(), Self::Error> {
            let outcome = CutoffImmediate::cut_off(&self.real);
            self.trace.register_entry(2);
            outcome
        }
    }
    impl Drop for AudioInstrumented {
        fn drop(&mut self) {
            self.trace.register_drop();
        }
    }
    impl Drop for SpeechInstrumented {
        fn drop(&mut self) {
            self.trace.register_drop();
        }
    }

    type EventValue = EventWithCutoff<ErrorControlSpeech, ErrorStreamAudio>;
    type Client = ClientInput<ErrorControlSpeech, ErrorStreamAudio>;
    type Strand = ThreadInput<SpeechInstrumented, AudioInstrumented>;

    struct Trial {
        engine: Espeak,
        producer: ProducerAudio<4>,
        processor: ProcessorAudio<4>,
        trace: Arc<Trace>,
        codes: Codes,
        cuts: usize,
        effect_verified: bool,
    }

    /// The cut of one event reaches both controls without reserving.
    fn check_cut_of_event(control: &ControlSpeech, audio: &ControlAudio) -> Result<(), io::Error> {
        let event = domain::KeyEvent {
            released_resource: false,
            symbol: 0xFFE3,
            current_status: 0,
            unichar: 0,
            source_code: 37,
        };
        let policy = PolicyCutoffKeyboard::OnlyControl;
        let cutoff = keyboard_common::without_reserving("entrada.helper_reservo", || {
            infrastructure_wayland::input_cutoff::cut_per_event(event, policy, control, audio)
        })?;
        let worked = cutoff.result_cutoff == Some(Ok(()));
        keyboard_common::require(worked, "entrada.control_positivo_o_helper")
    }

    impl Trace {
        /// A trace whose control thread is the current one.
        fn new() -> Arc<Self> {
            Arc::new(Self {
                control: thread::current().id(),
                order: [const { AtomicU8::new(0) }; 8],
                following: AtomicUsize::new(0),
                cutoff_in_control: AtomicBool::new(false),
                drop_in_other_thread: AtomicBool::new(false),
                destroyed: AtomicUsize::new(0),
            })
        }
    }

    /// A voice and an audio with something pending, which the first cut must remove.
    fn prepare() -> Result<(Trial, SpeechInstrumented, AudioInstrumented), Box<dyn Error>> {
        // The global cycle is prepared before opening the monitor or creating its threads.
        let preparation = PreparationEspeak::new()?;
        let mut engine = Espeak::make(preparation, ConfigurationEspeak::default())?;
        let (audio, mut producer, processor) = create_stream_audio::<4>(2)?;
        let control_speech = engine.control();
        keyboard_common::control_positive();
        check_cut_of_event(&control_speech, &audio)?;
        let mark = audio
            .current_item()
            .ok_or_else(|| keyboard_common::failure("entrada.sin_marca"))?;
        producer.prepare_generation(&mark)?;
        producer.author(&[0.5, 0.25])?;
        engine.launch("anuncio anterior al corte", Priority::Enqueue)?;
        let trace = Trace::new();
        let voice = SpeechInstrumented {
            real: control_speech,
            trace: Arc::clone(&trace),
        };
        let audio = AudioInstrumented {
            real: audio,
            trace: Arc::clone(&trace),
        };
        let trial = Trial {
            engine,
            producer,
            processor,
            trace,
            codes: Codes::default(),
            cuts: 0,
            effect_verified: false,
        };
        Ok((trial, voice, audio))
    }

    fn receive(
        client: &mut Client,
        wait_period: &mut ffi_linux::WaitEpoll,
        upper_bound: Instant,
    ) -> Result<EventValue, Box<dyn Error>> {
        loop {
            // Consuming before draining avoids losing a notice between empty and epoll.
            client.consume_notice()?;
            let (outcome, reservations) = ffi_linux::count_reservations(|| client.next_event());
            if reservations != 0 {
                return Err(keyboard_common::failure("entrada.getter_reservo").into());
            }
            if let Some(input_event) = outcome? {
                return Ok(input_event);
            }
            let remaining = upper_bound
                .checked_duration_since(Instant::now())
                .ok_or_else(|| keyboard_common::failure("entrada.evento_vencido"))?;
            wait_period.wait_until_ready(Some(remaining))?;
        }
    }

    impl Trial {
        fn check_trace(&self) -> Result<(), Box<dyn Error>> {
            let sequence_length = self.cuts * 2;
            if self.trace.following.load(Ordering::Acquire) != sequence_length
                || self.trace.cutoff_in_control.load(Ordering::Acquire)
            {
                return Err(keyboard_common::failure("entrada.corte_hilo_o_cantidad").into());
            }
            for (item_position, order) in self.trace.order[..sequence_length].iter().enumerate() {
                let anticipated = if item_position.is_multiple_of(2) {
                    1
                } else {
                    2
                };
                if order.load(Ordering::Acquire) != anticipated {
                    return Err(keyboard_common::failure("entrada.orden_corte").into());
                }
            }
            Ok(())
        }

        fn check_effect(&mut self) -> Result<(), Box<dyn Error>> {
            if self.producer.author(&[1.0]) != Err(ErrorStreamAudio::GenerationObsolete) {
                return Err(keyboard_common::failure("entrada.audio_no_obsoleto").into());
            }
            let mut output_result = [9.0; 4];
            if self
                .processor
                .execute_processing(&mut output_result)
                .dropped_items
                != 2
                || output_result
                    .iter()
                    .any(|demonstration| demonstration.to_bits() != 0)
            {
                return Err(keyboard_common::failure("entrada.pcm_no_descartado").into());
            }
            crate::cancelled_voice::check_cancelled(&mut self.engine)?;
            self.effect_verified = true;
            Ok(())
        }

        fn inspect_state(
            &mut self,
            delivered: &EventValue,
            expected: EventCutoff,
            policy: PolicyCutoffKeyboard,
        ) -> Result<(), Box<dyn Error>> {
            let must_cut = expected.must_cut(policy);
            require_cut(must_cut, delivered.result_cutoff.as_ref())?;
            self.cuts += usize::from(must_cut);
            self.check_trace()?;
            expected.validate(delivered.input_event, &mut self.codes)?;
            if must_cut && !self.effect_verified {
                self.check_effect()?;
            }
            Ok(())
        }
    }

    fn check_events(
        trial: &mut Trial,
        client: &mut Client,
        policy: PolicyCutoffKeyboard,
        upper_bound: Instant,
    ) -> Result<(), Box<dyn Error>> {
        let mut wait_period = ffi_linux::WaitEpoll::new()?;
        wait_period.add_to_end(client.descriptor_notice().as_fd(), 1, false)?;
        keyboard_common::say("preparado")?;
        for (item_index, project_data) in EVENTS_CUTOFF.into_iter().enumerate() {
            let delivered_value = receive(client, &mut wait_period, upper_bound)?;
            trial.inspect_state(&delivered_value, project_data, policy)?;
            keyboard_common::say(&format!("evento {item_index}"))?;
        }
        if !trial.effect_verified {
            return Err(keyboard_common::failure("entrada.sin_cortes").into());
        }
        Ok(())
    }

    fn shut(threadlet: Strand, trace: &Trace) -> Result<(), Box<dyn Error>> {
        keyboard_common::stop_cleanly(threadlet)?;
        let dropped_here = !trace.drop_in_other_thread.load(Ordering::Acquire)
            && trace.destroyed.load(Ordering::Acquire) == 2;
        Ok(keyboard_common::require(
            dropped_here,
            "entrada.drop_fuera_control",
        )?)
    }

    fn policy_of_the_test() -> Result<PolicyCutoffKeyboard, Box<dyn Error>> {
        match std::env::var("BLINDTEXT_PRUEBA_CAPTURA")?.as_str() {
            "corte-todas" => Ok(PolicyCutoffKeyboard::AnyKeystroke),
            "corte-control" => Ok(PolicyCutoffKeyboard::OnlyControl),
            _ => Err(keyboard_common::failure("entrada.modo_invalido").into()),
        }
    }

    pub fn execute() -> Result<(), Box<dyn Error>> {
        let (mut trial, voice, audio) = prepare()?;
        let policy = policy_of_the_test()?;
        let runtime = keyboard_common::validate_session_private()?;
        let direction_value = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
        let upper_bound = Instant::now() + Duration::from_secs(20);
        let config = ConfigurationServiceInput {
            direction_value: &direction_value,
            monitor: ConfigurationMonitor::default(),
            capacity_output: 32,
            policy_cutoff: policy,
            limit_opening: upper_bound,
        };
        let (threadlet, mut client) = start_service_input(config, voice, audio)?;
        check_events(&mut trial, &mut client, policy, upper_bound)?;
        keyboard_common::wait_marker(&runtime, "permitir-cierre")?;
        shut(threadlet, &trial.trace)?;
        drop(client);
        drop(trial);
        println!("corte cerrado");
        Ok(())
    }
}
#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}
#[cfg(not(target_os = "linux"))]
fn main() {}
