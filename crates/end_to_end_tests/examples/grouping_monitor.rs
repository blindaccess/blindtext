//! Manual probe of the shortcut reconfiguration window.

// Returns inline errors outside the measured zone; a box inside the counter would alter the test.
#![allow(clippy::result_large_err)]

#[cfg(target_os = "linux")]
#[path = "keyboard_common/mod.rs"]
#[allow(dead_code)]
mod keyboard_common;

#[cfg(target_os = "linux")]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(target_os = "linux")]
#[allow(clippy::result_large_err)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use infrastructure_wayland::{ConfigurationMonitor, MonitorKeyboard};
    use std::io::Write;
    use std::time::{Duration, Instant};

    let runtime = keyboard_common::validate_session_private()?;
    let direction_value = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
    let limit_global = Instant::now() + Duration::from_secs(20);
    let mut monitor = MonitorKeyboard::open_with_shortcuts_exact(
        &direction_value,
        ConfigurationMonitor::default(),
        &[],
        &[(97, 0)],
        limit_global,
    )?;
    keyboard_common::control_positive();
    println!("preparado");
    std::io::stdout().flush()?;

    read_pair(&mut monitor, 97, limit_global)?;
    println!("inicial a");
    std::io::stdout().flush()?;
    read_pair(&mut monitor, 98, limit_global)?;
    println!("inicial b");
    std::io::stdout().flush()?;
    keyboard_common::wait_marker(&runtime, "permitir-reconfigurar")?;

    let startup_state = Instant::now();
    let limit_window = startup_state + Duration::from_millis(10);
    schedule(&mut monitor, &[], &[(97, 0)], None, startup_state)?;
    schedule(
        &mut monitor,
        &[],
        &[(99, 0)],
        None,
        startup_state + Duration::from_millis(5),
    )?;
    schedule(
        &mut monitor,
        &[],
        &[(98, 0)],
        None,
        startup_state + Duration::from_millis(9),
    )?;
    let before = state_measured(&monitor)?;
    if before.limit_pending != Some(limit_window) || before.sent_items != 0 {
        return Err(keyboard_common::failure("teclado.ventana_no_conservada").into());
    }
    let early = manage(&mut monitor, startup_state + Duration::from_millis(9))?;
    if early.sent_items != 0 || early.limit_pending != Some(limit_window) {
        return Err(keyboard_common::failure("teclado.envio_anticipado").into());
    }

    reject_without_change(&mut monitor, before, limit_global)?;
    wait_until(limit_window, limit_global)?;
    let delivered_message = manage(&mut monitor, Instant::now())?;
    if delivered_message.sent_items != 1 || delivered_message.limit_pending.is_some() {
        return Err(keyboard_common::failure("teclado.envio_no_confirmado").into());
    }
    wait_confirmation(&mut monitor, 1, limit_global)?;
    println!("reconfigurado b");
    std::io::stdout().flush()?;
    read_pair(&mut monitor, 97, limit_global)?;
    println!("nueva a");
    std::io::stdout().flush()?;
    read_pair(&mut monitor, 98, limit_global)?;
    println!("nueva b");
    std::io::stdout().flush()?;

    many_updates(&mut monitor, limit_global)?;
    println!("muchas actualizaciones confirmadas");
    std::io::stdout().flush()?;
    keyboard_common::wait_marker(&runtime, "permitir-cierre")?;
    monitor.shut()?;
    println!("agrupacion cerrada");
    Ok(())
}

#[cfg(target_os = "linux")]
fn schedule(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
    modifiers: &[u32],
    keystrokes: &[(u32, u32)],
    masks: Option<infrastructure_wayland::shortcuts::MasksLock>,
    currently: std::time::Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    let (outcome, reservations) = ffi_linux::count_reservations(|| {
        monitor.schedule_shortcuts(modifiers, keystrokes, masks, currently)
    });
    if reservations != 0 {
        return Err(keyboard_common::failure("teclado.programar_reservo").into());
    }
    outcome?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn manage(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
    currently: std::time::Instant,
) -> Result<infrastructure_wayland::StateShortcuts, Box<dyn std::error::Error>> {
    let (outcome, reservations) = ffi_linux::count_reservations(|| {
        monitor.handle_shortcuts(currently, std::time::Duration::from_secs(2))
    });
    if reservations != 0 {
        return Err(keyboard_common::failure("teclado.atender_reservo").into());
    }
    Ok(outcome?)
}

#[cfg(target_os = "linux")]
fn state_measured(
    monitor: &infrastructure_wayland::MonitorKeyboard,
) -> Result<infrastructure_wayland::StateShortcuts, Box<dyn std::error::Error>> {
    let (current_status, reservations) =
        ffi_linux::count_reservations(|| monitor.state_shortcuts());
    if reservations != 0 {
        return Err(keyboard_common::failure("teclado.estado_reservo").into());
    }
    Ok(current_status)
}

// Ask for something that does not fit. A reservation is a failure of its own, and not the refusal.
#[cfg(target_os = "linux")]
fn refuse(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
    (modifiers, keystrokes): (&[u32], &[(u32, u32)]),
    masks: Option<infrastructure_wayland::shortcuts::MasksLock>,
    accepted: &'static str,
) -> Result<(), Box<dyn std::error::Error>> {
    let now = std::time::Instant::now();
    let (outcome, reservations) = ffi_linux::count_reservations(|| {
        monitor.schedule_shortcuts(modifiers, keystrokes, masks, now)
    });
    if reservations != 0 {
        return Err(keyboard_common::failure("teclado.programar_reservo").into());
    }
    match outcome {
        Err(infrastructure_wayland::ErrorMonitorKeyboard::CapacityShortcuts(_)) => Ok(()),
        Err(error) => Err(error.into()),
        Ok(()) => Err(keyboard_common::failure(accepted).into()),
    }
}

#[cfg(target_os = "linux")]
fn reject_without_change(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
    state_previous: infrastructure_wayland::StateShortcuts,
    upper_bound: std::time::Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    use infrastructure_wayland::shortcuts::MasksLock;

    let too_many_modifiers = [0_u32; 257];
    refuse(
        monitor,
        (&too_many_modifiers, &[(97, 0)]),
        None,
        "teclado.acepto_demasiados_modificadores",
    )?;
    let too_many_keystrokes = [(97_u32, 0_u32); 257];
    refuse(
        monitor,
        (&[], &too_many_keystrokes),
        None,
        "teclado.acepto_demasiadas_pulsaciones",
    )?;
    let mut table_expanded = [(0_u32, 0_u32); 256];
    for (item_index, input_entry) in table_expanded.iter_mut().enumerate() {
        *input_entry = (
            u32::try_from(item_index)
                .map_err(|_| keyboard_common::failure("teclado.indice_invalido"))?,
            0,
        );
    }
    let masks = MasksLock {
        capital_letters: 2,
        numeric: 16,
    };
    refuse(
        monitor,
        (&[], &table_expanded),
        Some(masks),
        "teclado.acepto_expansion_excesiva",
    )?;
    let current_item = state_measured(monitor)?;
    if current_item != state_previous || current_item.sent_items != 0 {
        return Err(keyboard_common::failure("teclado.rechazo_altero_estado").into());
    }
    if std::time::Instant::now() >= upper_bound {
        return Err(keyboard_common::failure("teclado.plazo_global").into());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn wait_confirmation(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
    quantity: u64,
    upper_bound: std::time::Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    while std::time::Instant::now() < upper_bound {
        if keyboard_common::next_event_measured(monitor)?.is_some() {
            return Err(keyboard_common::failure("teclado.evento_inesperado_en_control").into());
        }
        let current_status = state_measured(monitor)?;
        if current_status.confirmed_items == quantity && !current_status.in_flight {
            return Ok(());
        }
        keyboard_common::wait_a_millisecond(upper_bound);
    }
    Err(keyboard_common::failure("teclado.confirmacion_vencida").into())
}

#[cfg(target_os = "linux")]
fn many_updates(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
    limit_global: std::time::Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    use std::time::{Duration, Instant};

    for item_index in 0..16_u32 {
        let symbol = if item_index.is_multiple_of(2) { 99 } else { 98 };
        let startup_state = Instant::now();
        let expiry = startup_state + Duration::from_millis(10);
        schedule(monitor, &[], &[(symbol, 0)], None, startup_state)?;
        wait_until(expiry, limit_global)?;
        let delivered_message = manage(monitor, Instant::now())?;
        let anticipated = u64::from(item_index) + 2;
        if delivered_message.sent_items != anticipated {
            return Err(keyboard_common::failure("teclado.secuencia_envios_incorrecta").into());
        }
        wait_confirmation(monitor, anticipated, limit_global)?;
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn wait_until(
    goal: std::time::Instant,
    limit_global: std::time::Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    if goal > limit_global {
        return Err(keyboard_common::failure("teclado.plazo_global").into());
    }
    while std::time::Instant::now() < goal {
        keyboard_common::wait_a_millisecond(goal);
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn read_pair(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
    symbol: u32,
    upper_bound: std::time::Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut quantity = 0_u8;
    let mut source_code = 0_u16;
    let mut current_status = 0_u32;
    while quantity < 2 && std::time::Instant::now() < upper_bound {
        if let Some(input_event) = keyboard_common::next_event_measured(monitor)? {
            if input_event.symbol != symbol {
                return Err(keyboard_common::failure("teclado.simbolo_no_esperado").into());
            }
            keyboard_common::validate_event(
                input_event,
                quantity,
                symbol,
                &mut source_code,
                &mut current_status,
            )?;
            quantity += 1;
        } else {
            keyboard_common::wait_a_millisecond(upper_bound);
        }
    }
    if quantity != 2 {
        return Err(keyboard_common::failure("teclado.falta_pareja").into());
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn main() {}
