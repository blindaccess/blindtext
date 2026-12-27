#[path = "learning_probe/protocol.rs"]
mod protocol;

use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use application_layer::LearningAnnouncement;
use domain::{OperatingMode, PolicyCutoffKeyboard, ReaderCommand};
use ffi_linux::count_reservations;
use infrastructure_wayland::modifiers::{ProfileKeyboard, prepare_modifiers_reader};
use infrastructure_wayland::shortcut_table::{AssociationShortcut, TableShortcuts};
use infrastructure_wayland::{
    CauseLearning, ConfigurationMonitor, DecisionLearning, ErrorMonitorKeyboard, LearningKeyboard,
    MonitorKeyboard, ProcessorShortcuts, StateLearning,
};

use crate::keyboard_common;
use crate::pcm_learning::{AudioLearning, Outcome, failure, handle_measured, require};

const ASSOCIATIONS: [AssociationShortcut; 2] = [
    AssociationShortcut {
        operation_mode: OperatingMode::Focus,
        symbol: 97,
        modifiers_virtual: 1,
        state_xkb: 0,
        reader_command: ReaderCommand::GoToTheCharacterNext,
    },
    AssociationShortcut {
        operation_mode: OperatingMode::Navigation,
        symbol: 97,
        modifiers_virtual: 1,
        state_xkb: 0,
        reader_command: ReaderCommand::GoTOTheWordNext,
    },
];

type EventReceived = infrastructure_wayland::EventLearning<
    infrastructure_speech::ErrorControlSpeech,
    infrastructure_audio::ErrorStreamAudio,
>;

#[derive(Clone, Copy)]
struct Step {
    symbol: u32,
    released_resource: bool,
    decision: DecisionLearning,
    indicator: &'static str,
}

struct Probe {
    session: LearningKeyboard<'static>,
    audio: AudioLearning,
    codes: [u16; 5],
    upper_bound: Instant,
    runtime: PathBuf,
}

impl Probe {
    fn new_instance(operation_mode: OperatingMode) -> Outcome<Self> {
        let runtime = keyboard_common::validate_session_private()?;
        let direction_value = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
        let upper_bound = Instant::now() + Duration::from_secs(70);
        let audio = AudioLearning::new_item()?;
        let monitor = MonitorKeyboard::open_with_shortcuts_exact(
            &direction_value,
            ConfigurationMonitor::default(),
            &[0xff63],
            &[],
            upper_bound,
        )?;
        let processor = ProcessorShortcuts::new_item(
            TableShortcuts::new_instance(&ASSOCIATIONS)?,
            prepare_modifiers_reader(ProfileKeyboard::Desktop, false, &[])?,
            operation_mode,
        );
        let session = LearningKeyboard::new_item(monitor, processor)?;
        Ok(Self {
            session,
            audio,
            codes: [0; 5],
            upper_bound,
            runtime,
        })
    }

    #[allow(clippy::result_large_err)] // La medición conserva el error inline del monitor.
    fn activate(&mut self) -> Outcome<()> {
        mark("preparado")?;
        let (outcome, reservations) = count_reservations(|| self.session.enter());
        require(reservations == 0, "aprendizaje.entrar_reservo")?;
        outcome?;
        self.wait_state(StateLearning::ActiveState)?;
        self.audio
            .announce(&mut self.session, LearningAnnouncement::TurnedOn)?;
        mark("aprendizaje activo")
    }

    fn wait_state(&mut self, anticipated: StateLearning) -> Outcome<()> {
        loop {
            require(
                Instant::now() < self.upper_bound,
                "aprendizaje.plazo_estado",
            )?;
            if handle_measured(&mut self.session)? == anticipated {
                return Ok(());
            }
            std::thread::park_timeout(Duration::from_millis(1));
        }
    }

    fn step(&mut self, step: Step) -> Outcome<()> {
        loop {
            require(
                Instant::now() < self.upper_bound,
                "aprendizaje.plazo_evento",
            )?;
            if let Some(delivered_value) = self.following()? {
                self.validate_value(&step, delivered_value.plot.input_event)?;
                if let Some(cutoff) = delivered_value.plot.result_cutoff {
                    cutoff?;
                }
                let decision = delivered_value.decision?;
                require(decision == step.decision, "aprendizaje.decision_inesperada")?;
                self.explain(step.symbol, decision)?;
                return mark(step.indicator);
            }
            std::thread::park_timeout(Duration::from_millis(1));
        }
    }

    #[allow(clippy::result_large_err)] // La medición no empaqueta el fallo en heap.
    fn following(&mut self) -> Outcome<Option<EventReceived>> {
        handle_measured(&mut self.session)?;
        let (outcome, reservations) = count_reservations(|| {
            self.session.next_event_with_cutoff(
                PolicyCutoffKeyboard::AnyKeystroke,
                &self.audio.voice,
                &self.audio.audio,
            )
        });
        require(reservations == 0, "aprendizaje.lectura_reservo")?;
        let delivered_value = outcome?;
        if let Some(input_event) = delivered_value.as_ref() {
            require(
                input_event.plot.result_cutoff.is_some()
                    != input_event.plot.input_event.released_resource,
                "aprendizaje.corte_no_coincide",
            )?;
        }
        Ok(delivered_value)
    }

    fn validate_value(
        &mut self,
        step: &Step,
        input_event: infrastructure_wayland::keyboard::EventKeyboard,
    ) -> Outcome<()> {
        require(
            input_event.symbol == step.symbol
                && input_event.released_resource == step.released_resource,
            "aprendizaje.evento_inesperado",
        )?;
        require(input_event.source_code != 0, "aprendizaje.codigo_cero")?;
        let item_index = index_key(step.symbol)?;
        if step.released_resource {
            require(
                self.codes[item_index] == input_event.source_code,
                "aprendizaje.pareja_codigo",
            )?;
            self.codes[item_index] = 0;
        } else {
            self.codes[item_index] = input_event.source_code;
        }
        Ok(())
    }

    fn explain(&mut self, symbol: u32, decision: DecisionLearning) -> Outcome<()> {
        if let DecisionLearning::Describe(reader_command) = decision {
            let object_name = match symbol {
                0xff63 => "Insert",
                97 => "a",
                98 => "b",
                0xffe3 => "Control izquierdo",
                _ => return Err(failure("aprendizaje.nombre_ausente").into()),
            };
            self.audio.announce(
                &mut self.session,
                LearningAnnouncement::Key {
                    object_name,
                    reader_command,
                },
            )?;
        }
        Ok(())
    }

    fn renew_six_seconds(&mut self) -> Outcome<()> {
        let hasta = Instant::now() + Duration::from_secs(6);
        while Instant::now() < hasta {
            require(
                handle_measured(&mut self.session)? == StateLearning::ActiveState,
                "aprendizaje.renovacion_no_activa",
            )?;
            std::thread::park_timeout(Duration::from_millis(20));
        }
        mark("aprendizaje renovado")
    }

    fn wait_file(&self, object_name: &str) -> Outcome<()> {
        while !self.runtime.join(object_name).is_file() {
            require(
                Instant::now() < self.upper_bound,
                "aprendizaje.plazo_cierre",
            )?;
            std::thread::park_timeout(Duration::from_millis(1));
        }
        Ok(())
    }

    fn verify_expiry(mut self) -> Outcome<()> {
        mark("aprendizaje watchdog esperando")?;
        self.wait_file("permitir-lectura")?;
        let error = handle_measured(&mut self.session)
            .err()
            .ok_or_else(|| failure("aprendizaje.watchdog_sobrevivio"))?;
        let error = error
            .downcast_ref::<infrastructure_wayland::ErrorLearning>()
            .ok_or_else(|| failure("aprendizaje.watchdog_error_ajeno"))?;
        require(
            matches!(
                error.cause,
                CauseLearning::Monitor(ErrorMonitorKeyboard::CaptureExpired { .. })
            ),
            "aprendizaje.watchdog_causa",
        )?;
        require(
            self.session.current_status() == StateLearning::Failure,
            "aprendizaje.watchdog_no_terminal",
        )?;
        mark("aprendizaje watchdog confirmado")?;
        self.wait_file("permitir-cierre")?;
        require(
            self.session.shut().is_err(),
            "aprendizaje.watchdog_cierre_oculto",
        )?;
        mark("aprendizaje cerrado")
    }
}

pub(super) fn execute() -> Outcome<()> {
    let operation_mode = match std::env::var("BLINDTEXT_MODO_APRENDIZAJE").as_deref() {
        Ok("foco") | Err(_) => OperatingMode::Focus,
        Ok("navegacion") => OperatingMode::Navigation,
        _ => return Err(failure("aprendizaje.modo_invalido").into()),
    };
    let mut probe = Probe::new_instance(operation_mode)?;
    keyboard_common::control_positive();
    probe.activate()?;
    if std::env::var("BLINDTEXT_APRENDIZAJE_FINAL").as_deref() == Ok("watchdog") {
        return probe.verify_expiry();
    }
    protocol::sequence_help(&mut probe, operation_mode)?;
    probe.renew_six_seconds()?;
    protocol::sequence_output(&mut probe)?;
    complete(probe)
}

fn mark(spoken_text: &str) -> Outcome<()> {
    println!("{spoken_text}");
    std::io::stdout().flush()?;
    Ok(())
}

fn index_key(symbol: u32) -> Outcome<usize> {
    Ok(match symbol {
        0xff63 => 0,
        97 => 1,
        98 => 2,
        0xffe3 => 3,
        0xff1b => 4,
        _ => return Err(failure("aprendizaje.simbolo_sin_nombre").into()),
    })
}

fn complete(mut probe: Probe) -> Outcome<()> {
    probe.wait_state(StateLearning::Normal)?;
    probe
        .audio
        .announce(&mut probe.session, LearningAnnouncement::TurnedOff)?;
    mark("aprendizaje liberado")?;
    protocol::pair_free(&mut probe)?;
    probe.wait_file("permitir-cierre")?;
    probe.session.shut()?;
    mark("aprendizaje cerrado")
}
