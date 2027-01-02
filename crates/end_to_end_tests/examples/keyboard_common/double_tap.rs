//! Common implementation of the double-tap probes; does not measure latency.

use crate::keyboard_common::{self as common, Outcome};
use application_layer::reader_keys::{AssignmentModifier, ModifiersVirtual};
use domain::KeyEvent;
use infrastructure_wayland::shortcuts::Shortcuts;
use infrastructure_wayland::{ConfigurationMonitor, MonitorKeyboard};
use std::time::{Duration, Instant};

const CAPS_LOCK: u32 = 0xFFE5;
const ESCAPE: u32 = 0xFF1B;

#[derive(Clone, Copy)]
pub struct CodesKeyboard {
    pub caps: u16,
    pub escape: u16,
    pub letter: u16,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OperatingMode {
    Simple,
    Quick,
    Slow,
}

impl OperatingMode {
    fn from_environment() -> Result<Self, std::io::Error> {
        match std::env::var("BLINDTEXT_PRUEBA_CAPTURA").as_deref() {
            Ok("doble-simple") => Ok(Self::Simple),
            Ok("doble-rapido") => Ok(Self::Quick),
            Ok("doble-lento") => Ok(Self::Slow),
            _ => Err(common::failure("teclado.modo_invalido")),
        }
    }

    /// How many taps of the lock key arrive; some compositors keep the second quick one.
    const fn taps(self, notify_second_fast: bool) -> u8 {
        match self {
            Self::Quick if notify_second_fast => 2,
            Self::Simple | Self::Quick => 1,
            Self::Slow => 2,
        }
    }

    const fn letter_expected(self) -> u32 {
        match self {
            Self::Quick => 65,
            Self::Simple | Self::Slow => 97,
        }
    }
}

struct Probe {
    monitor: MonitorKeyboard,
    modifiers: ModifiersVirtual,
    // Known codes: they are demanded, and each raw event is written.
    codes: Option<CodesKeyboard>,
    limit: Instant,
    /// The last press of the lock key.
    caps: Option<KeyEvent>,
}

pub fn execute(codes: Option<CodesKeyboard>, notify_second_fast: bool) -> Outcome {
    let mode = OperatingMode::from_environment()?;
    let runtime = common::validate_session_private()?;
    let mut probe = Probe::open(codes)?;
    probe.check_taps(mode.taps(notify_second_fast))?;
    common::check_pair(mode.letter_expected(), || probe.next_letter())?;
    common::say("letra recibida")?;
    probe.check_restart()?;
    common::close(probe.monitor, &runtime, "doble cerrado")
}

#[allow(clippy::result_large_err)] // keeps the errors of the monitor inline.
impl Probe {
    fn open(codes: Option<CodesKeyboard>) -> Outcome<Self> {
        let limit = Instant::now() + Duration::from_secs(20);
        let modifiers = ModifiersVirtual::new(&[AssignmentModifier {
            symbol: CAPS_LOCK,
            mask: 2,
        }])?;
        let shortcuts = Shortcuts::exact(&[CAPS_LOCK], &[]);
        let monitor = common::open_ready(shortcuts, ConfigurationMonitor::default(), limit)?;
        Ok(Self {
            monitor,
            modifiers,
            codes,
            limit,
            caps: None,
        })
    }

    /// A key that is down when the service starts again is forgotten, and it counts when it is pressed.
    fn check_restart(&mut self) -> Outcome {
        let press = self
            .caps
            .ok_or_else(|| common::failure("teclado.sin_bloqueo"))?;
        self.check_modifiers(press, 2)?;
        self.modifiers.restart_service();
        let is_clear = self.modifiers.current_items() == 0;
        common::require(is_clear, "teclado.virtual_no_reiniciado")?;
        self.check_modifiers(press, 2)
    }

    /// The escape key tells that the capture is working; then come the taps of the lock key.
    fn check_taps(&mut self, taps: u8) -> Outcome {
        self.read_key(ESCAPE, self.codes.map(|codes| codes.escape), 0)?;
        for tap in 1..=taps {
            self.read_key(CAPS_LOCK, self.codes.map(|codes| codes.caps), 2)?;
            common::say(&format!("caps {tap}"))?;
        }
        Ok(())
    }

    /// The press and the release of a key that is not a letter, with the virtual modifiers it
    /// holds while it is down.
    fn read_key(&mut self, symbol: u32, code: Option<u16>, held: u32) -> Outcome {
        let press = self.next_event()?;
        validate_key(press, false, code, symbol)?;
        self.check_modifiers(press, held)?;
        self.caps = (symbol == CAPS_LOCK).then_some(press).or(self.caps);
        let release = self.next_event()?;
        validate_key(release, true, Some(press.source_code), symbol)?;
        self.check_modifiers(release, 0)
    }

    /// A letter keeps its own code and holds no virtual modifier.
    fn next_letter(&mut self) -> Outcome<KeyEvent> {
        let event = self.next_event()?;
        let is_own = self
            .codes
            .is_none_or(|codes| codes.letter == event.source_code);
        common::require(is_own, "teclado.codigo_letra_invalido")?;
        self.check_modifiers(event, 0)?;
        Ok(event)
    }

    fn next_event(&mut self) -> Outcome<KeyEvent> {
        let event = common::wait_event(&mut self.monitor, self.limit)?;
        if self.codes.is_some() {
            write_raw(event);
        }
        Ok(event)
    }

    /// The processor gives the same event, with the modifiers held.
    fn check_modifiers(&mut self, event: KeyEvent, held: u32) -> Outcome {
        let modifiers = &mut self.modifiers;
        let processed = common::without_reserving("teclado.virtual_procesar_reservo", || {
            modifiers.execute_processing(event)
        })??;
        let is_same = processed.key == event && processed.modifiers_virtual == held;
        Ok(common::require(is_same, "teclado.virtual_evento_alterado")?)
    }
}

fn validate_key(
    event: KeyEvent,
    released: bool,
    code: Option<u16>,
    symbol: u32,
) -> Result<(), std::io::Error> {
    let unichar = if symbol == ESCAPE { 27 } else { 0 };
    let is_own =
        event.released_resource == released && event.symbol == symbol && event.unichar == unichar;
    common::require(is_own, "teclado.evento_propio_invalido")?;
    let right_code = event.source_code != 0 && code.is_none_or(|code| code == event.source_code);
    common::require(right_code, "teclado.codigo_propio_invalido")
}

fn write_raw(event: KeyEvent) {
    println!(
        "crudo liberada {} estado {} simbolo {} unichar {} codigo {}",
        event.released_resource,
        event.current_status,
        event.symbol,
        event.unichar,
        event.source_code
    );
}
