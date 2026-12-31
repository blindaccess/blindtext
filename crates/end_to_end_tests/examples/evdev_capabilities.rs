//! Passive test against real devices of the VM; it does not read keys or capture.
#![forbid(unsafe_code)]
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod linux {
    use ffi_linux::{DeviceInput, Errno, count_reservations};
    use std::error::Error;
    use std::io;
    use std::os::fd::{AsFd, AsRawFd};
    use std::path::PathBuf;

    type Outcome<T> = Result<T, Box<dyn Error>>;

    pub(super) fn execute() -> Outcome<()> {
        let (device_index, scenario) = read_arguments()?;
        let descriptors_before = amount_descriptors()?;
        let outcome = DeviceInput::open_resource(device_index);
        match scenario.as_str() {
            "teclado" => check_device(outcome?, device_index, true),
            "otro" => check_device(outcome?, device_index, false),
            _ => {
                let Err(error) = outcome else {
                    return Err(failure("evdev.apertura_debio_fallar").into());
                };
                check_refusal(error, &scenario)?;
                assert_eq!(
                    amount_descriptors()?,
                    descriptors_before,
                    "fallar dejó descriptores abiertos"
                );
                Ok(())
            }
        }
    }

    /// The number of the device and what is expected from it.
    fn read_arguments() -> Outcome<(u32, String)> {
        let mut arguments = std::env::args().skip(1);
        let device_index = arguments
            .next()
            .ok_or_else(|| failure("evdev.indice_ausente"))?;
        let scenario = arguments
            .next()
            .ok_or_else(|| failure("evdev.escenario_ausente"))?;
        if arguments.next().is_some() {
            return Err(failure("evdev.argumentos_sobrantes").into());
        }
        Ok((device_index.parse()?, scenario))
    }

    fn check_refusal(error: Errno, scenario: &str) -> Outcome<()> {
        let is_expected = match scenario {
            "denegado" => matches!(error, Errno::ACCESS | Errno::PERM),
            "ausente" => error == Errno::NOENT,
            "nodo" => error == Errno::NODEV,
            "enlace" => error == Errno::LOOP,
            _ => return Err(failure("evdev.escenario_invalido").into()),
        };
        assert!(is_expected, "{scenario}: {error}");
        println!("apertura rechazada: {scenario}, {error}");
        Ok(())
    }

    /// A device that opens has safe flags, is classified without reserving and is closed at the end.
    fn check_device(device: DeviceInput, device_index: u32, is_keyboard: bool) -> Outcome<()> {
        device.set_clock_monotonic()?;
        println!("reloj monotónico aceptado por el kernel");
        let descriptor = device.as_fd().as_raw_fd();
        validate_flags(descriptor)?;
        let (_, control) = count_reservations(|| std::hint::black_box(vec![0_u8; 4096]));
        assert!(control > 0);
        let (detected, reservations) =
            count_reservations(|| std::hint::black_box(device.capabilities()).is_keyboard());
        assert_eq!((detected, reservations), (is_keyboard, 0));
        println!(
            "event{device_index}: teclado={detected}, descriptor={descriptor}, reservas_clasificar={reservations}"
        );
        drop(device);
        let path = PathBuf::from(format!("/proc/self/fd/{descriptor}"));
        assert!(
            !path.try_exists()?,
            "el descriptor siguió abierto tras Drop"
        );
        println!("descriptor cerrado por Drop");
        Ok(())
    }
    fn validate_flags(descriptor: i32) -> Outcome<()> {
        let information = std::fs::read_to_string(format!("/proc/self/fdinfo/{descriptor}"))?;
        let input_value = information
            .lines()
            .find_map(|text_line| text_line.strip_prefix("flags:"))
            .ok_or_else(|| failure("evdev.flags_ausentes"))?
            .trim();
        let option_flags = u64::from_str_radix(input_value, 8)?;
        assert_eq!(option_flags & 3, 0, "el descriptor no es de solo lectura");
        assert_ne!(option_flags & 0o4000, 0, "falta O_NONBLOCK");
        assert_ne!(option_flags & 0o2_000_000, 0, "falta O_CLOEXEC");
        println!("banderas reales verificadas: {option_flags:o}");
        Ok(())
    }

    fn amount_descriptors() -> io::Result<usize> {
        std::fs::read_dir("/proc/self/fd")?
            .try_fold(0, |quantity, input_entry| input_entry.map(|_| quantity + 1))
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
