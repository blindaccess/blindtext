//! Test resources that identify and use exclusively our own uinput keyboards.
#![allow(dead_code, unused_imports)] // Each probe uses some of the shared operations.
use ffi_linux::{
    CaptureInput, ConfigurationKeyboardVirtual, DeviceInput, Errno, ErrorReadingInput,
    EventInputRaw, InterestSocket, KeyboardVirtual, StateKeyVirtual, count_reservations,
    wait_socket,
};
use std::{
    error::Error,
    io,
    os::fd::AsFd,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[path = "transmit_key.rs"]
mod transmit_key;
pub(crate) use transmit_key::transmit_message;

pub type Outcome<T> = Result<T, Box<dyn Error>>;

/// A keyboard of the test whose device is already published.
pub struct Published {
    pub keyboard: KeyboardVirtual,
    pub path: PathBuf,
    pub index: u32,
}

impl Published {
    pub fn new(name: &str, codes: &[u16]) -> Outcome<Self> {
        let keyboard = make(name, codes)?;
        let path = file_path(&keyboard);
        let index = wait_node(&path)?;
        Ok(Self {
            keyboard,
            path,
            index,
        })
    }

    /// Another opening of the device that takes its events for itself.
    pub fn capture(&self) -> Outcome<CaptureInput> {
        Ok(open_monotonic(self.index)?.capture_record()?)
    }

    pub fn send(&mut self, code: u16, state: StateKeyVirtual) -> Outcome<()> {
        transmit_message(&mut self.keyboard, code, state)
    }
}

/// A name that no other keyboard has, because none is searched for by its capabilities.
pub fn unique_name(prefix: &str) -> Outcome<String> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    Ok(format!("{prefix}-{}-{now}", std::process::id()))
}

/// The type, the code and the value of an event.
pub type Raw = (u16, u16, i32);

/// The mark that ends each group of events.
pub const SYNC: Raw = (0, 0, 0);

pub fn raw(event: &EventInputRaw) -> Raw {
    (event.value_type, event.source_code, event.input_value)
}

/// The key counter of this thread works: a reservation is seen.
pub fn check_counter() {
    let (_, control) = count_reservations(|| std::hint::black_box(vec![0_u8; 4096]));
    assert!(control > 0, "el control positivo no detectó reservas");
}

pub fn require(holds: bool, code: &'static str) -> Outcome<()> {
    if holds {
        Ok(())
    } else {
        Err(failure(code).into())
    }
}

pub fn make(object_name: &str, codes: &[u16]) -> Outcome<KeyboardVirtual> {
    let configuration = ConfigurationKeyboardVirtual::new(object_name, codes)?;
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

/// A device with captured events, or a passive one.
pub trait ReadsEvents {
    fn read_events(&mut self, events: &mut [EventInputRaw]) -> Result<usize, ErrorReadingInput>;
}

impl ReadsEvents for CaptureInput {
    fn read_events(&mut self, events: &mut [EventInputRaw]) -> Result<usize, ErrorReadingInput> {
        self.read_from(events)
    }
}

impl ReadsEvents for DeviceInput {
    fn read_events(&mut self, events: &mut [EventInputRaw]) -> Result<usize, ErrorReadingInput> {
        self.read_from(events)
    }
}

/// Nothing waits to be read.
pub fn check_drained(device: &mut impl ReadsEvents, code: &'static str) -> Outcome<()> {
    let mut extra = [EventInputRaw::default(); 64];
    for _ in 0..8 {
        match device.read_events(&mut extra) {
            Err(ErrorReadingInput::Platform(Errno::AGAIN)) => return Ok(()),
            Err(ErrorReadingInput::Platform(Errno::INTR)) => {}
            Err(error) => return Err(error.into()),
            Ok(_) => break,
        }
    }
    Err(failure(code).into())
}

pub fn receive<const N: usize>(
    device: &mut (impl ReadsEvents + AsFd),
) -> Outcome<[EventInputRaw; N]> {
    let upper_bound = Instant::now() + Duration::from_secs(2);
    let mut events = [EventInputRaw::default(); N];
    let mut quantity = 0;
    while quantity < events.len() {
        match device.read_events(&mut events[quantity..]) {
            Ok(0) => return Err(failure("prueba.lectura_vacia").into()),
            Ok(read_values) => quantity += read_values,
            Err(ErrorReadingInput::Platform(Errno::AGAIN | Errno::INTR)) => {
                wait_socket(&*device, InterestSocket::Reading, upper_bound)?;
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
