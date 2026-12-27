//! Linux probe for the immediate cut associated with each keyboard event.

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
use std::cell::Cell;
#[cfg(target_os = "linux")]
use std::io::Write;
#[cfg(target_os = "linux")]
use std::os::fd::AsFd;
#[cfg(target_os = "linux")]
use std::sync::Arc;
#[cfg(target_os = "linux")]
use std::time::Instant;

#[cfg(target_os = "linux")]
#[allow(clippy::result_large_err)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use domain::PolicyCutoffKeyboard;
    use infrastructure_wayland::{ConfigurationMonitor, MonitorKeyboard};
    use std::time::Duration;

    let operation_mode = OperatingMode::from_environment()?;
    let runtime = keyboard_common::validate_session_private()?;
    let direction_value = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
    let upper_bound = Instant::now() + Duration::from_secs(15);
    let policy = match operation_mode {
        OperatingMode::All => PolicyCutoffKeyboard::AnyKeystroke,
        OperatingMode::Control => PolicyCutoffKeyboard::OnlyControl,
    };
    let current_status = StateFalse::default();
    let voice = SpeechFalse {
        current_status: &current_status,
    };
    let audio = AudioFalse {
        current_status: &current_status,
    };
    let controls = ControlsFalse {
        current_status: &current_status,
        voice: &voice,
        audio: &audio,
    };
    let notice = Arc::new(ffi_linux::Alarm::new_item()?);
    let notice_callback = Arc::clone(&notice);
    let mut monitor = MonitorKeyboard::open_with_notice(
        &direction_value,
        ConfigurationMonitor::default(),
        upper_bound,
        move || notice_callback.wake().map_err(std::io::Error::from),
    )?;
    let wait_period = ffi_linux::WaitEpoll::new_item()?;
    wait_period.add_to_end(notice.as_fd(), 1, false)?;
    wait_period.add_to_end(monitor.descriptor_results_control(), 2, false)?;
    let mut wait_input = WaitInput {
        notice,
        wait_period,
    };

    keyboard_common::control_positive();
    println!("preparado");
    std::io::stdout().flush()?;

    let mut codes = [0_u16; 4];
    for (item_index, data_event) in crate::protocol_cutoff::EVENTS_CUTOFF
        .iter()
        .copied()
        .enumerate()
    {
        check_event(
            &mut monitor,
            policy,
            &controls,
            &mut codes,
            (item_index, data_event),
            &mut wait_input,
            upper_bound,
        )?;
    }
    check_totals(&current_status, operation_mode)?;
    close_monitor(monitor, &runtime)
}

#[cfg(target_os = "linux")]
struct WaitInput {
    notice: Arc<ffi_linux::Alarm>,
    wait_period: ffi_linux::WaitEpoll,
}

#[cfg(target_os = "linux")]
#[allow(clippy::result_large_err)]
fn check_event(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
    policy: domain::PolicyCutoffKeyboard,
    controls: &ControlsFalse<'_>,
    codes: &mut [u16; 4],
    step: (usize, (u32, u32, bool, usize)),
    wait_period: &mut WaitInput,
    upper_bound: Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    let (item_index, (symbol, unichar, released_resource, index_key)) = step;
    let must_cut = !released_resource
        && (policy == domain::PolicyCutoffKeyboard::AnyKeystroke
            || matches!(symbol, 0xFFE3 | 0xFFE4));
    while Instant::now() < upper_bound {
        // Clearing before the drain avoids losing the notice between None and the wait.
        wait_period.notice.consume()?;
        // The getter collects results, but does not clear its notice descriptor.
        monitor.handle_control(Instant::now(), std::time::Duration::from_secs(2))?;
        // The counts are read first; the getter is the first consuming action on the event.
        let audio_before = controls.current_status.audio.get();
        let speech_before = controls.current_status.voice.get();
        let order_before = controls.current_status.long_order.get();
        let (outcome, reservations) = ffi_linux::count_reservations(|| {
            monitor.next_event_with_cutoff(policy, controls.voice, controls.audio)
        });
        if reservations != 0 {
            return Err(keyboard_common::failure("teclado.getter_con_corte_reservo").into());
        }
        let Some(delivered_value) = outcome? else {
            let remaining = upper_bound
                .checked_duration_since(Instant::now())
                .ok_or_else(|| keyboard_common::failure("teclado.evento_vencido"))?;
            wait_period.wait_period.wait_until_ready(Some(remaining))?;
            continue;
        };

        check_effect_immediate(
            controls.current_status,
            order_before,
            audio_before,
            speech_before,
            must_cut,
        )?;
        match (must_cut, &delivered_value.result_cutoff) {
            (true, Some(Ok(()))) | (false, None) => {}
            _ => return Err(keyboard_common::failure("teclado.resultado_corte_inesperado").into()),
        }
        validate_event_raw(
            delivered_value.input_event,
            symbol,
            unichar,
            released_resource,
            index_key,
            codes,
        )?;
        println!("evento {item_index}");
        std::io::stdout().flush()?;
        return Ok(());
    }
    Err(keyboard_common::failure("teclado.evento_vencido").into())
}

#[cfg(target_os = "linux")]
fn check_effect_immediate(
    current_status: &StateFalse,
    order_before: u8,
    audio_before: u32,
    speech_before: u32,
    must_cut: bool,
) -> Result<(), std::io::Error> {
    let audio_expected = if must_cut {
        audio_before.saturating_add(1)
    } else {
        audio_before
    };
    let speech_expected = if must_cut {
        speech_before.saturating_add(1)
    } else {
        speech_before
    };
    if current_status.audio.get() != audio_expected || current_status.voice.get() != speech_expected
    {
        return Err(keyboard_common::failure("teclado.cortes_no_coinciden"));
    }
    let order_expected = order_before.saturating_add(if must_cut { 2 } else { 0 });
    if current_status.long_order.get() != order_expected {
        return Err(keyboard_common::failure("teclado.orden_de_corte_invalido"));
    }
    if must_cut {
        let order = current_status.order.get();
        let index_audio = usize::from(order_before);
        let index_speech = index_audio.saturating_add(1);
        if order.get(index_audio) != Some(&1) || order.get(index_speech) != Some(&2) {
            return Err(keyboard_common::failure(
                "teclado.audio_no_se_corto_primero",
            ));
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn validate_event_raw(
    input_event: infrastructure_wayland::keyboard::EventKeyboard,
    symbol: u32,
    unichar: u32,
    released_resource: bool,
    index_key: usize,
    codes: &mut [u16; 4],
) -> Result<(), std::io::Error> {
    if input_event.released_resource != released_resource
        || input_event.symbol != symbol
        || input_event.unichar != unichar
    {
        return Err(keyboard_common::failure("teclado.evento_raw_no_coincide"));
    }
    if input_event.source_code == 0 {
        return Err(keyboard_common::failure("teclado.codigo_cero"));
    }
    if released_resource {
        if codes.get(index_key).copied() != Some(input_event.source_code) {
            return Err(keyboard_common::failure(
                "teclado.codigo_press_release_no_coincide",
            ));
        }
    } else if let Some(source_code) = codes.get_mut(index_key) {
        *source_code = input_event.source_code;
    } else {
        return Err(keyboard_common::failure("teclado.codigo_ausente"));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn check_totals(
    current_status: &StateFalse,
    operation_mode: OperatingMode,
) -> Result<(), std::io::Error> {
    let cuts_expected: u32 = if operation_mode == OperatingMode::All {
        4
    } else {
        2
    };
    if current_status.audio.get() != cuts_expected || current_status.voice.get() != cuts_expected {
        return Err(keyboard_common::failure("teclado.total_de_cortes_invalido"));
    }
    let long_expected = usize::try_from(cuts_expected)
        .ok()
        .and_then(|quantity| quantity.checked_mul(2))
        .ok_or_else(|| keyboard_common::failure("teclado.traza_fuera_de_rango"))?;
    if usize::from(current_status.long_order.get()) != long_expected {
        return Err(keyboard_common::failure("teclado.traza_incompleta"));
    }
    for item_index in 0_usize..long_expected {
        let anticipated = if item_index.is_multiple_of(2) { 1 } else { 2 };
        if current_status.order.get().get(item_index).copied() != Some(anticipated) {
            return Err(keyboard_common::failure(
                "teclado.audio_no_se_corto_primero",
            ));
        }
    }
    println!("cortes comprobados: {cuts_expected}");
    std::io::stdout().flush()?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn close_monitor(
    monitor: infrastructure_wayland::MonitorKeyboard,
    runtime: &std::path::Path,
) -> Result<(), Box<dyn std::error::Error>> {
    keyboard_common::wait_marker(runtime, "permitir-cierre")?;
    monitor.shut()?;
    println!("corte cerrado");
    Ok(())
}

#[cfg(target_os = "linux")]
struct ControlsFalse<'a> {
    current_status: &'a StateFalse,
    voice: &'a SpeechFalse<'a>,
    audio: &'a AudioFalse<'a>,
}

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OperatingMode {
    All,
    Control,
}

#[cfg(target_os = "linux")]
impl OperatingMode {
    fn from_environment() -> Result<Self, std::io::Error> {
        match std::env::var("BLINDTEXT_PRUEBA_CAPTURA").as_deref() {
            Ok("corte-todas") => Ok(Self::All),
            Ok("corte-control") => Ok(Self::Control),
            _ => Err(keyboard_common::failure("teclado.modo_invalido")),
        }
    }
}

#[cfg(target_os = "linux")]
#[derive(Default)]
struct StateFalse {
    voice: Cell<u32>,
    audio: Cell<u32>,
    order: Cell<[u8; 8]>,
    long_order: Cell<u8>,
}

#[cfg(target_os = "linux")]
impl StateFalse {
    fn register_entry(&self, mark: u8) -> Result<(), &'static str> {
        let item_index = usize::from(self.long_order.get());
        let mut order = self.order.get();
        let Some(destination) = order.get_mut(item_index) else {
            return Err("traza llena");
        };
        *destination = mark;
        self.order.set(order);
        let Some(length) = self.long_order.get().checked_add(1) else {
            return Err("contador lleno");
        };
        self.long_order.set(length);
        Ok(())
    }
}

#[cfg(target_os = "linux")]
struct SpeechFalse<'a> {
    current_status: &'a StateFalse,
}

#[cfg(target_os = "linux")]
impl application_layer::CutoffImmediate for SpeechFalse<'_> {
    type Error = &'static str;

    fn cut_off(&self) -> Result<(), Self::Error> {
        self.current_status
            .voice
            .set(self.current_status.voice.get().saturating_add(1));
        self.current_status.register_entry(2)
    }
}

#[cfg(target_os = "linux")]
struct AudioFalse<'a> {
    current_status: &'a StateFalse,
}

#[cfg(target_os = "linux")]
impl application_layer::CutoffImmediate for AudioFalse<'_> {
    type Error = &'static str;

    fn cut_off(&self) -> Result<(), Self::Error> {
        self.current_status
            .audio
            .set(self.current_status.audio.get().saturating_add(1));
        self.current_status.register_entry(1)
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {}
