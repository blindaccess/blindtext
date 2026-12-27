//! Input worker fixture with real controls, inside a private GNOME.
#![cfg_attr(target_os = "linux", allow(clippy::result_large_err))]

#[cfg(target_os = "linux")]
#[path = "keyboard_common/mod.rs"]
#[allow(dead_code)]
mod keyboard_common;

#[cfg(target_os = "linux")]
#[path = "keyboard_common/cutoff.rs"]
mod protocol_cutoff;

#[cfg(target_os = "linux")]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(target_os = "linux")]
mod linux {
    use crate::keyboard_common;
    use application_layer::{AudioOutput, CutoffImmediate, SpeechEngine};
    use domain::{PolicyCutoffKeyboard, Priority};
    use ffi_espeak::PreparationEspeak;
    use infrastructure_audio::{
        ControlAudio, ErrorStreamAudio, ProcessorAudio, ProducerAudio, create_stream_audio,
    };
    use infrastructure_speech::{ConfigurationEspeak, ControlSpeech, ErrorControlSpeech, Espeak};
    use infrastructure_wayland::{
        ClientInput, ConfigurationMonitor, ConfigurationServiceInput, EventWithCutoff,
        ReasonEndInput, ThreadInput, start_service_input,
    };
    use std::error::Error;
    use std::io::Write;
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
        codes: [u16; 4],
        cuts: usize,
        effect_verified: bool,
    }

    fn prepare() -> Result<(Trial, SpeechInstrumented, AudioInstrumented), Box<dyn Error>> {
        // The global cycle is prepared before opening the monitor or creating its threads.
        let preparation = PreparationEspeak::new_instance()?;
        let mut engine = Espeak::make(preparation, ConfigurationEspeak::default())?;
        let (audio, mut producer, processor) = create_stream_audio::<4>(2)?;
        let control_speech = engine.control();
        keyboard_common::control_positive();
        let input_event = infrastructure_wayland::keyboard::EventKeyboard {
            released_resource: false,
            symbol: 0xFFE3,
            current_status: 0,
            unichar: 0,
            source_code: 37,
        };
        let (cutoff, reservations) = ffi_linux::count_reservations(|| {
            infrastructure_wayland::input_cutoff::cut_per_event(
                input_event,
                PolicyCutoffKeyboard::OnlyControl,
                &control_speech,
                &audio,
            )
        });
        if reservations != 0 || cutoff.result_cutoff != Some(Ok(())) {
            return Err(keyboard_common::failure("entrada.control_positivo_o_helper").into());
        }
        let mark = audio
            .current_item()
            .ok_or_else(|| keyboard_common::failure("entrada.sin_marca"))?;
        producer.prepare_generation(&mark)?;
        producer.author(&[0.5, 0.25])?;
        engine.launch("anuncio anterior al corte", Priority::Enqueue)?;
        let trace = Arc::new(Trace {
            control: thread::current().id(),
            order: [const { AtomicU8::new(0) }; 8],
            following: AtomicUsize::new(0),
            cutoff_in_control: AtomicBool::new(false),
            drop_in_other_thread: AtomicBool::new(false),
            destroyed: AtomicUsize::new(0),
        });
        let voice = SpeechInstrumented {
            real: control_speech,
            trace: Arc::clone(&trace),
        };
        let audio = AudioInstrumented {
            real: audio,
            trace: Arc::clone(&trace),
        };
        Ok((
            Trial {
                engine,
                producer,
                processor,
                trace,
                codes: [0; 4],
                cuts: 0,
                effect_verified: false,
            },
            voice,
            audio,
        ))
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
            let mut voice = [0.0; 256];
            if self.engine.synthesize(&mut voice)?.samples != 0 {
                return Err(keyboard_common::failure("entrada.voz_no_cancelada").into());
            }
            self.effect_verified = true;
            Ok(())
        }

        fn inspect_state(
            &mut self,
            delivered_value: &EventValue,
            project_data: (u32, u32, bool, usize),
            policy: PolicyCutoffKeyboard,
        ) -> Result<(), Box<dyn Error>> {
            let (symbol, unichar, released_resource, index_key) = project_data;
            let must_cut = !released_resource
                && (policy == PolicyCutoffKeyboard::AnyKeystroke
                    || matches!(symbol, 0xFFE3 | 0xFFE4));
            match (must_cut, &delivered_value.result_cutoff) {
                (true, Some(Ok(()))) | (false, None) => {}
                _ => return Err(keyboard_common::failure("entrada.resultado_corte").into()),
            }
            if must_cut {
                self.cuts += 1;
            }
            self.check_trace()?;
            let input_event = delivered_value.input_event;
            if input_event.symbol != symbol
                || input_event.unichar != unichar
                || input_event.released_resource != released_resource
                || input_event.source_code == 0
            {
                return Err(keyboard_common::failure("entrada.evento_diferente").into());
            }
            if released_resource {
                if self.codes[index_key] != input_event.source_code {
                    return Err(keyboard_common::failure("entrada.codigo_diferente").into());
                }
            } else {
                self.codes[index_key] = input_event.source_code;
            }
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
        let mut wait_period = ffi_linux::WaitEpoll::new_item()?;
        wait_period.add_to_end(client.descriptor_notice().as_fd(), 1, false)?;
        println!("preparado");
        std::io::stdout().flush()?;
        for (item_index, project_data) in crate::protocol_cutoff::EVENTS_CUTOFF
            .iter()
            .copied()
            .enumerate()
        {
            let delivered_value = receive(client, &mut wait_period, upper_bound)?;
            trial.inspect_state(&delivered_value, project_data, policy)?;
            println!("evento {item_index}");
            std::io::stdout().flush()?;
        }
        if !trial.effect_verified {
            return Err(keyboard_common::failure("entrada.sin_cortes").into());
        }
        Ok(())
    }

    fn shut(threadlet: Strand, trace: &Trace) -> Result<(), Box<dyn Error>> {
        threadlet.request_stop()?;
        let end_point = threadlet.wait_until_ready()?;
        if end_point.reason_code != ReasonEndInput::Stop
            || end_point.detail.is_some()
            || end_point.event_no_published.is_some()
            || end_point.request_shutdown.0.is_some()
            || end_point.request_shutdown.1.is_some()
            || end_point.error_shutdown.is_some()
            || end_point.error_notice_final.is_some()
            || end_point.crash.is_some()
        {
            return Err(keyboard_common::failure("entrada.cierre_no_limpio").into());
        }
        drop(end_point);
        if trace.drop_in_other_thread.load(Ordering::Acquire)
            || trace.destroyed.load(Ordering::Acquire) != 2
        {
            return Err(keyboard_common::failure("entrada.drop_fuera_control").into());
        }
        Ok(())
    }

    pub fn execute() -> Result<(), Box<dyn Error>> {
        let (mut trial, voice, audio) = prepare()?;
        let policy = match std::env::var("BLINDTEXT_PRUEBA_CAPTURA")?.as_str() {
            "corte-todas" => PolicyCutoffKeyboard::AnyKeystroke,
            "corte-control" => PolicyCutoffKeyboard::OnlyControl,
            _ => return Err(keyboard_common::failure("entrada.modo_invalido").into()),
        };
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
