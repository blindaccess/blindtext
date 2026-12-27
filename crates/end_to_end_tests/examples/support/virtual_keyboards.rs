//! Test resources that identify and use exclusively our own uinput keyboards.
#![allow(dead_code)] // Cada sonda usa un subconjunto de las operaciones compartidas.
use ffi_linux::{
    CaptureInput, ConfigurationKeyboardVirtual, DeviceInput, Errno, ErrorReadingInput,
    EventInputRaw, InterestSocket, KeyboardVirtual, ResultEmptyingVirtual, StateKeyVirtual,
    wait_socket,
};
use std::{
    error::Error,
    io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
pub type Outcome<T> = Result<T, Box<dyn Error>>;

pub fn make(object_name: &str, codes: &[u16]) -> Outcome<KeyboardVirtual> {
    let configuration = ConfigurationKeyboardVirtual::new_instance(object_name, codes)?;
    Ok(KeyboardVirtual::make(&configuration)?)
}

pub fn file_path(keyboard: &KeyboardVirtual) -> PathBuf {
    PathBuf::from("/sys/devices/virtual/input").join(keyboard.sysname())
}

pub fn open_monotonic(item_index: u32) -> Outcome<DeviceInput> {
    let device = DeviceInput::open_resource(item_index)?;
    device.set_clock_monotonic()?;
    Ok(device)
}

pub fn wait_node(file_path: &Path) -> Outcome<u32> {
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
    Err(failure("prueba.nodo_no_publicado").into())
}

pub fn wait_removal(file_path: &Path) -> Outcome<()> {
    let upper_bound = Instant::now() + Duration::from_secs(3);
    while Instant::now() < upper_bound {
        if !file_path.try_exists()? {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Err(failure("prueba.dispositivo_no_retirado").into())
}

pub fn transmit_message(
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

pub fn receive<const N: usize>(capture: &mut CaptureInput) -> Outcome<[EventInputRaw; N]> {
    let upper_bound = Instant::now() + Duration::from_secs(2);
    let mut events = [EventInputRaw::default(); N];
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

pub fn check_descriptor_closed(descriptor: i32) {
    let current_status = std::fs::symlink_metadata(format!("/proc/self/fd/{descriptor}"));
    assert!(matches!(current_status, Err(error) if error.kind() == io::ErrorKind::NotFound));
}

pub fn failure(source_code: &'static str) -> io::Error {
    io::Error::other(source_code)
}
