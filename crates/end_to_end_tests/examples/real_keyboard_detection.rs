//! Monitor without capture or emission; independence tested only with own uinput devices.
#![forbid(unsafe_code)]

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod linux {
    use ffi_linux::{
        ConfigurationKeyboardVirtual, DeviceInput, InterestSocket, KeyboardVirtual, input_identity,
        wait_socket,
    };
    use infrastructure_input::{IdentifierKeyboard, MonitorKeyboards, ValidityKeyboard};
    use std::{
        error::Error,
        fs, io,
        os::fd::AsRawFd,
        path::PathBuf,
        time::{Duration, Instant, SystemTime, UNIX_EPOCH},
    };

    type Outcome<T> = Result<T, Box<dyn Error>>;

    pub(super) fn execute() -> Outcome<()> {
        let descriptors_initial = amount_descriptors()?;
        let name_prefix = format!(
            "blindtext-deteccion-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        );
        let first_element = make(&name_prefix, "inicial", true)?;
        let index_to = item_index(&first_element)?;
        let mut monitor = MonitorKeyboards::open_resource()?;
        let descriptor = monitor
            .descriptor()
            .ok_or_else(|| error("sin_descriptor"))?
            .as_raw_fd();
        let id_a = check_initial(&mut monitor, index_to)?;
        check_additions_removals(&mut monitor, &name_prefix, first_element, id_a)?;
        check_shutdown(monitor, descriptor, descriptors_initial)?;
        println!(
            "detección pasiva: alta inicial, dos altas posteriores, tres bajas y generaciones crecientes comprobadas"
        );
        println!(
            "botón excluido, otro teclado conservado al retirar uno, acceso sin captura y cierre sin fuga de FD comprobados"
        );
        println!(
            "solo uinput propios; el monitor no activa captura y el control la toma un instante en su propio teclado; no emite teclas, no acredita hotplug productivo del lector ni latencia"
        );
        Ok(())
    }

    fn check_initial(monitor: &mut MonitorKeyboards, index_to: u32) -> Outcome<IdentifierKeyboard> {
        let starting = monitor.inspect()?;
        let id_a = look_up(monitor, index_to).ok_or_else(|| error("sin_alta_inicial"))?;
        require(
            starting.registrations.contains(&id_a),
            "inicial_no_informado",
        )?;
        check_continuity(monitor, id_a)?;
        test_independence(index_to)?;
        Ok(id_a)
    }

    fn check_additions_removals(
        monitor: &mut MonitorKeyboards,
        name_prefix: &str,
        first_element: KeyboardVirtual,
        id_a: IdentifierKeyboard,
    ) -> Outcome<()> {
        let second_item = make(name_prefix, "nuevo", true)?;
        let index_b = item_index(&second_item)?;
        let id_b = wait_addition(monitor, index_b)?;
        require(id_b.generation > id_a.generation, "generacion_no_crece")?;
        let button = check_exclusion_button(monitor, name_prefix)?;
        withdraw(monitor, first_element, id_a)?;
        check_continuity(monitor, id_b)?;
        check_recreation(monitor, name_prefix, second_item, id_b)?;
        drop(button);
        Ok(())
    }

    fn check_exclusion_button(
        monitor: &mut MonitorKeyboards,
        name_prefix: &str,
    ) -> Outcome<KeyboardVirtual> {
        let button = make(name_prefix, "boton", false)?;
        let index_button = item_index(&button)?;
        let report = monitor.retry_exploration()?;
        require(report.problems.is_empty(), "reintento_incierto")?;
        require(
            look_up(monitor, index_button).is_none(),
            "boton_no_es_teclado",
        )?;
        Ok(button)
    }

    fn check_recreation(
        monitor: &mut MonitorKeyboards,
        name_prefix: &str,
        second_item: KeyboardVirtual,
        id_b: IdentifierKeyboard,
    ) -> Outcome<()> {
        let third = make(name_prefix, "recreado", true)?;
        let index_c = item_index(&third)?;
        let id_c = wait_addition(monitor, index_c)?;
        require(
            id_c.generation > id_b.generation,
            "recreacion_reusa_generacion",
        )?;
        withdraw(monitor, second_item, id_b)?;
        check_continuity(monitor, id_c)?;
        withdraw(monitor, third, id_c)?;
        Ok(())
    }

    fn check_shutdown(
        mut monitor: MonitorKeyboards,
        descriptor: i32,
        descriptors_initial: usize,
    ) -> Outcome<()> {
        monitor.shut();
        monitor.shut();
        require(monitor.descriptor().is_none(), "descriptor_tras_cierre")?;
        require(
            fs::read_link(format!("/proc/self/fd/{descriptor}")).is_err(),
            "fd_watch_abierto",
        )?;
        drop(monitor);
        require(
            amount_descriptors()? == descriptors_initial,
            "fuga_descriptores",
        )?;
        Ok(())
    }

    fn make(name_prefix: &str, suffix: &str, keyboard: bool) -> Outcome<KeyboardVirtual> {
        let codes: Vec<u16> = if keyboard {
            (1..=31).collect()
        } else {
            vec![272]
        };
        let configuration =
            ConfigurationKeyboardVirtual::new_instance(&format!("{name_prefix}-{suffix}"), &codes)?;
        Ok(KeyboardVirtual::make(&configuration)?)
    }

    fn item_index(keyboard: &KeyboardVirtual) -> Outcome<u32> {
        let file_path = PathBuf::from("/sys/devices/virtual/input").join(keyboard.sysname());
        let upper_bound = Instant::now() + Duration::from_secs(3);
        loop {
            for input_entry in fs::read_dir(&file_path)? {
                let object_name = input_entry?.file_name();
                let Some(number) = object_name
                    .to_str()
                    .and_then(|s| s.strip_prefix("event"))
                    .and_then(|s| s.parse::<u32>().ok())
                else {
                    continue;
                };
                if fs::symlink_metadata(format!("/dev/input/event{number}")).is_ok() {
                    return Ok(number);
                }
            }
            require(Instant::now() < upper_bound, "nodo_no_publicado")?;
            std::thread::yield_now();
        }
    }

    fn look_up(monitor: &MonitorKeyboards, item_index: u32) -> Option<IdentifierKeyboard> {
        monitor
            .keyboards()
            .find(|t| t.identifier.item_index == item_index)
            .map(|t| t.identifier)
    }

    fn wait_addition(
        monitor: &mut MonitorKeyboards,
        item_index: u32,
    ) -> Outcome<IdentifierKeyboard> {
        let upper_bound = Instant::now() + Duration::from_secs(4);
        loop {
            let report = monitor.inspect()?;
            require(!report.loss_changes, "perdida_inesperada")?;
            if let Some(id) = look_up(monitor, item_index) {
                require(report.registrations.contains(&id), "alta_no_informada")?;
                return Ok(id);
            }
            wait_until_ready(monitor, upper_bound)?;
        }
    }

    fn withdraw(
        monitor: &mut MonitorKeyboards,
        keyboard: KeyboardVirtual,
        id: IdentifierKeyboard,
    ) -> Outcome<()> {
        drop(keyboard);
        let upper_bound = Instant::now() + Duration::from_secs(4);
        loop {
            let report = monitor.inspect()?;
            require(!report.loss_changes, "perdida_inesperada")?;
            if look_up(monitor, id.item_index).is_none() {
                require(report.removals.contains(&id), "baja_no_informada")?;
                return Ok(());
            }
            wait_until_ready(monitor, upper_bound)?;
        }
    }

    fn wait_until_ready(monitor: &MonitorKeyboards, upper_bound: Instant) -> Outcome<()> {
        require(Instant::now() < upper_bound, "plazo_agotado")?;
        let descriptor = monitor
            .descriptor()
            .ok_or_else(|| error("monitor_cerrado"))?;
        wait_socket(descriptor, InterestSocket::Reading, upper_bound)?;
        Ok(())
    }

    fn check_continuity(monitor: &MonitorKeyboards, id: IdentifierKeyboard) -> Outcome<()> {
        require(
            monitor
                .keyboards()
                .any(|t| t.identifier == id && t.validity == ValidityKeyboard::ConfirmedState),
            "teclado_restante_alterado",
        )
    }

    fn test_independence(item_index: u32) -> Outcome<()> {
        let first_element = DeviceInput::open_resource(item_index)?;
        let second_item = DeviceInput::open_resource(item_index)?;
        require(
            input_identity(&first_element)? == input_identity(&second_item)?,
            "identidades_distintas",
        )?;
        let capture = first_element.capture_record()?;
        capture.release_resource()?;
        Ok(())
    }

    fn amount_descriptors() -> Outcome<usize> {
        Ok(fs::read_dir("/proc/self/fd")?.count())
    }

    fn require(condition: bool, source_code: &'static str) -> Outcome<()> {
        if condition {
            Ok(())
        } else {
            Err(error(source_code).into())
        }
    }

    fn error(source_code: &'static str) -> io::Error {
        io::Error::other(source_code)
    }
}

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}

#[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
fn main() {}
