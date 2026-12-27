//! evdev state only from its own uinput, captured before emitting. The counter measures Rust
//! allocations of the thread; it does not measure the kernel's, nor latency. The explicit
//! duplication is a probe: it is left outside the production RAII close.
#![forbid(unsafe_code)]
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod linux {
    use ffi_linux::{
        CaptureInput, ConfigurationKeyboardVirtual, DeviceInput, Errno, ErrorReadingInput,
        EventInputRaw, InterestSocket, KeyboardVirtual, ResultEmptyingVirtual, StateKeyVirtual,
        count_reservations, wait_socket,
    };
    use std::error::Error;
    use std::io::{self, Read};
    use std::os::fd::{AsFd, AsRawFd};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
    type Outcome<T> = Result<T, Box<dyn Error>>;

    pub(super) fn execute() -> Outcome<()> {
        let object_name = format!(
            "blindtext-estado-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        );
        let codes: Vec<u16> = (1..=31).chain([48]).collect();
        let configuration = ConfigurationKeyboardVirtual::new_instance(&object_name, &codes)?;
        let mut source_object = KeyboardVirtual::make(&configuration)?;
        let file_path = PathBuf::from("/sys/devices/virtual/input").join(source_object.sysname());
        let item_index = wait_node(&file_path)?;
        let passive = DeviceInput::open_resource(item_index)?;
        let device = DeviceInput::open_resource(item_index)?;
        require(device.capabilities().is_keyboard(), "estado.capacidades")?;
        let mut guard = device.capture_record()?;
        let (_, control) = count_reservations(|| std::hint::black_box(vec![0_u8; 4096]));
        require(control > 0, "estado.contador_inactivo")?;
        require(
            !without_reservations(|| guard.synchronize_state_keys())?.there_is_pressed(),
            "estado.origen_no_neutro",
        )?;

        // Another opening sees the global state, but does not purge the captured queue.
        transmit_message(&mut source_object, 30, StateKeyVirtual::PressedKey)?;
        let current_status = without_reservations(|| passive.synchronize_state_keys())?;
        require(
            current_status.is_pressed(30) && current_status.there_is_pressed(),
            "estado.global",
        )?;
        check_pair(&receive::<2>(&mut guard)?, 30, 1)?;
        transmit_message(&mut source_object, 30, StateKeyVirtual::ReleasedResource)?;
        require(
            !without_reservations(|| guard.synchronize_state_keys())?.there_is_pressed(),
            "estado.release_no_reflejado",
        )?;
        remnants(&mut guard)?;

        // A client is kept after UNGRAB only to reproduce the race.
        transmit_message(&mut source_object, 48, StateKeyVirtual::PressedKey)?;
        let events = receive::<2>(&mut guard)?;
        check_pair(&events, 48, 1)?;
        let retained_external = events[0].input_value == 1;
        let descriptor_initial = guard.as_fd().as_raw_fd();
        let mut observer = std::fs::File::from(guard.as_fd().try_clone_to_owned()?);
        guard.release_resource()?;
        check_closed(descriptor_initial)?;
        let mut guard = DeviceInput::open_resource(item_index)?.capture_record()?;
        // The release is emitted under the second capture; never to the desktop.
        transmit_message(&mut source_object, 48, StateKeyVirtual::ReleasedResource)?;
        let current_status = without_reservations(|| guard.synchronize_state_keys())?;
        require(
            !current_status.is_pressed(48) && !current_status.there_is_pressed(),
            "estado.segundo_up",
        )?;
        remnants_observer(&mut observer)?;
        require(retained_external, "estado.trazado_externo_no_retenido")?;
        remnants(&mut guard)?;
        drop(observer);

        // A pending full cycle also disappears from this queue when queried.
        transmit_message(&mut source_object, 30, StateKeyVirtual::PressedKey)?;
        transmit_message(&mut source_object, 30, StateKeyVirtual::ReleasedResource)?;
        require(
            !without_reservations(|| guard.synchronize_state_keys())?.there_is_pressed(),
            "estado.ciclo_no_vacio",
        )?;
        remnants(&mut guard)?;

        source_object.release_resource()?;
        wait_removal(&file_path)?;
        require(
            guard.synchronize_state_keys() == Err(Errno::NODEV),
            "estado.retiro_sin_enodev",
        )?;
        let descriptor_final = guard.as_fd().as_raw_fd();
        drop(guard);
        check_closed(descriptor_final)?;
        drop(passive);
        println!("estado propio event{item_index}: global, purga por cliente y ENODEV comprobados");
        println!("carrera reproducida: observador externo retenido con snapshot vacío");
        println!("control EVIOCGKEY sin reservas Rust; no mide reservas ni esperas del kernel");
        Ok(())
    }

    fn without_reservations<T>(operation: impl FnOnce() -> Result<T, Errno>) -> Outcome<T> {
        let (outcome, reservations) = count_reservations(operation);
        require(reservations == 0, "estado.control_reservo_memoria_rust")?;
        Ok(outcome?)
    }

    fn check_pair(events: &[EventInputRaw; 2], source_code: u16, input_value: i32) -> Outcome<()> {
        require(
            (
                events[0].value_type,
                events[0].source_code,
                events[0].input_value,
            ) == (1, source_code, input_value)
                && (
                    events[1].value_type,
                    events[1].source_code,
                    events[1].input_value,
                ) == (0, 0, 0),
            "estado.par_inesperado",
        )
    }

    fn remnants(capture: &mut CaptureInput) -> Outcome<()> {
        let mut events = [EventInputRaw::default(); 64];
        let mut total = 0;
        for _ in 0..32 {
            require(total < 64, "estado.restos_excedidos")?;
            match capture.read_from(&mut events[..64 - total]) {
                Ok(0) => return Err(failure("estado.restos_fin").into()),
                Ok(quantity) => {
                    require(
                        events[..quantity].iter().all(|input_event| {
                            (
                                input_event.value_type,
                                input_event.source_code,
                                input_event.input_value,
                            ) == (0, 0, 0)
                        }),
                        "estado.key_no_purgado",
                    )?;
                    total += quantity;
                }
                Err(ErrorReadingInput::Platform(Errno::AGAIN)) => return Ok(()),
                Err(ErrorReadingInput::Platform(Errno::INTR)) => {}
                Err(error) => return Err(error.into()),
            }
        }
        Err(failure("estado.restos_sin_limite").into())
    }

    fn remnants_observer(observer: &mut std::fs::File) -> Outcome<()> {
        let mut bytes = [0_u8; 24 * 64];
        let mut total = 0;
        for _ in 0..32 {
            require(total < 64, "estado.observador_excedido")?;
            match observer.read(&mut bytes[..24 * (64 - total)]) {
                Ok(0) => return Err(failure("estado.observador_fin").into()),
                Ok(quantity) => {
                    let (events, remainder) = bytes[..quantity].as_chunks::<24>();
                    require(remainder.is_empty(), "estado.observador_parcial")?;
                    for input_event in events {
                        require(
                            u16::from_ne_bytes([input_event[16], input_event[17]]) == 0
                                && u16::from_ne_bytes([input_event[18], input_event[19]]) == 0,
                            "estado.release_no_perdido",
                        )?;
                    }
                    total += events.len();
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error.into()),
            }
        }
        Err(failure("estado.observador_sin_limite").into())
    }

    fn receive<const N: usize>(capture: &mut CaptureInput) -> Outcome<[EventInputRaw; N]> {
        let upper_bound = Instant::now() + Duration::from_secs(2);
        let mut events = [EventInputRaw::default(); N];
        let mut quantity = 0;
        while quantity < events.len() {
            require(Instant::now() < upper_bound, "estado.lectura_vencida")?;
            match capture.read_from(&mut events[quantity..]) {
                Ok(0) => return Err(failure("estado.lectura_vacia").into()),
                Ok(read_values) => quantity += read_values,
                Err(ErrorReadingInput::Platform(Errno::AGAIN | Errno::INTR)) => {
                    wait_socket(&*capture, InterestSocket::Reading, upper_bound)?;
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(events)
    }

    fn wait_node(file_path: &Path) -> Outcome<u32> {
        let upper_bound = Instant::now() + Duration::from_secs(3);
        while Instant::now() < upper_bound {
            if file_path.try_exists()? {
                for input_entry in std::fs::read_dir(file_path)? {
                    let object_name = input_entry?.file_name();
                    if let Some(item_index) = object_name
                        .to_str()
                        .and_then(|object_name| object_name.strip_prefix("event"))
                        .and_then(|item_index| item_index.parse::<u32>().ok())
                        && Path::new(&format!("/dev/input/event{item_index}")).exists()
                    {
                        return Ok(item_index);
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Err(failure("estado.nodo_no_publicado").into())
    }

    fn wait_removal(file_path: &Path) -> Outcome<()> {
        let upper_bound = Instant::now() + Duration::from_secs(3);
        while Instant::now() < upper_bound {
            if !file_path.try_exists()? {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Err(failure("estado.dispositivo_no_retirado").into())
    }

    fn transmit_message(
        keyboard: &mut KeyboardVirtual,
        source_code: u16,
        current_status: StateKeyVirtual,
    ) -> Outcome<()> {
        keyboard.enqueue_key(source_code, current_status)?;
        for _ in 0..32 {
            if keyboard.empty_pending()? == ResultEmptyingVirtual::CompleteItem {
                return Ok(());
            }
            std::thread::yield_now();
        }
        Err(failure("estado.salida_no_completada").into())
    }

    fn check_closed(descriptor: i32) -> Outcome<()> {
        match std::fs::symlink_metadata(format!("/proc/self/fd/{descriptor}")) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
            Ok(_) => Err(failure("estado.descriptor_no_cerrado").into()),
        }
    }

    fn require(condition: bool, source_code: &'static str) -> Outcome<()> {
        if condition {
            Ok(())
        } else {
            Err(failure(source_code).into())
        }
    }

    fn failure(source_code: &'static str) -> io::Error {
        io::Error::other(source_code)
    }
}

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}
#[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
fn main() {}
