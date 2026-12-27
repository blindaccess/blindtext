//! Capture and reading only of an own virtual keyboard in the test VM.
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
    use std::io;
    use std::os::fd::{AsFd, AsRawFd};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
    type Outcome<T> = Result<T, Box<dyn Error>>;

    pub(super) fn execute() -> Outcome<()> {
        let minimum: u128 = std::env::args()
            .nth(1)
            .ok_or_else(|| failure("prueba.reloj_ausente"))?
            .parse()?;
        let object_name = format!(
            "blindtext-prueba-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        );
        let codes: Vec<u16> = (1..=31).chain([48]).collect();
        let configuration = ConfigurationKeyboardVirtual::new_instance(&object_name, &codes)?;
        let mut keyboard = KeyboardVirtual::make(&configuration)?;
        let file_path = PathBuf::from("/sys/devices/virtual/input").join(keyboard.sysname());
        let item_index = wait_node(&file_path)?;
        let mut observer = DeviceInput::open_resource(item_index)?;
        observer.set_clock_monotonic()?;
        let device = DeviceInput::open_resource(item_index)?;
        device.set_clock_monotonic()?;
        assert!(device.capabilities().is_keyboard());
        let mut capture = device.capture_record()?;
        let descriptor = capture.as_fd().as_raw_fd();
        check_exclusion(item_index)?;
        let (_, control) = count_reservations(|| std::hint::black_box(vec![0_u8; 4096]));
        assert!(control > 0);
        let (outcome, reservations) = count_reservations(|| -> Outcome<[EventInputRaw; 4]> {
            transmit_message(&mut keyboard, 30, StateKeyVirtual::PressedKey)?;
            transmit_message(&mut keyboard, 30, StateKeyVirtual::ReleasedResource)?;
            assert_eq!(capture.read_from(&mut [])?, 0);
            receive_four(&mut capture)
        });
        let events = outcome?;
        assert_eq!(reservations, 0, "lectura/inyección reservó memoria Rust");
        for (input_event, anticipated) in
            events
                .iter()
                .zip([(1, 30, 1), (0, 0, 0), (1, 30, 0), (0, 0, 0)])
        {
            assert_eq!(
                (
                    input_event.value_type,
                    input_event.source_code,
                    input_event.input_value
                ),
                anticipated
            );
            assert!(input_event.seconds >= 0 && (0..1_000_000).contains(&input_event.microseconds));
            let nanos = u128::try_from(input_event.seconds)? * 1_000_000_000
                + u128::try_from(input_event.microseconds)? * 1000;
            assert!(
                (minimum..minimum + 120_000_000_000).contains(&nanos),
                "marca fuera del reloj monotónico de la VM"
            );
        }
        let mut destination = [EventInputRaw::default(); 4];
        assert_eq!(
            observer.read_from(&mut destination),
            Err(ErrorReadingInput::Platform(Errno::AGAIN)),
            "la captura dejó pasar eventos a otra apertura"
        );
        capture.release_resource()?;
        check_descriptor_closed(descriptor);
        let second_entry = observer.capture_record()?;
        let second_descriptor = second_entry.as_fd().as_raw_fd();
        drop(second_entry);
        check_descriptor_closed(second_descriptor);
        drop(DeviceInput::open_resource(item_index)?.capture_record()?);
        keyboard.release_resource()?;
        assert!(
            !file_path.try_exists()?,
            "el teclado virtual siguió publicado tras liberar"
        );
        println!(
            "teclado propio event{item_index}: capacidades, captura exclusiva, 4 eventos exactos, CLOCK_MONOTONIC y cero reservas comprobados"
        );
        println!(
            "captura explícita/Drop, rechazo EBUSY, cierre FD y destrucción uinput comprobados"
        );
        Ok(())
    }

    fn wait_node(file_path: &Path) -> Outcome<u32> {
        let upper_bound = Instant::now() + Duration::from_secs(3);
        while Instant::now() < upper_bound {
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
            std::thread::sleep(Duration::from_millis(10));
        }
        Err(failure("prueba.nodo_no_publicado").into())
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
        Err(failure("prueba.salida_no_completada").into())
    }

    fn receive_four(capture: &mut CaptureInput) -> Outcome<[EventInputRaw; 4]> {
        let upper_bound = Instant::now() + Duration::from_secs(2);
        let mut events = [EventInputRaw::default(); 4];
        let mut quantity = 0;
        while quantity < events.len() {
            match capture.read_from(&mut events[quantity..]) {
                Ok(read_values) => quantity += read_values,
                Err(ErrorReadingInput::Platform(Errno::AGAIN | Errno::INTR)) => {
                    wait_socket(&*capture, InterestSocket::Reading, upper_bound)?;
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(events)
    }

    fn check_exclusion(item_index: u32) -> Outcome<()> {
        let other_item = DeviceInput::open_resource(item_index)?;
        let descriptor = other_item.as_fd().as_raw_fd();
        assert!(matches!(other_item.capture_record(), Err(Errno::BUSY)));
        check_descriptor_closed(descriptor);
        Ok(())
    }

    fn check_descriptor_closed(descriptor: i32) {
        let current_status = std::fs::symlink_metadata(format!("/proc/self/fd/{descriptor}"));
        assert!(matches!(current_status, Err(error) if error.kind() == io::ErrorKind::NotFound));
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
