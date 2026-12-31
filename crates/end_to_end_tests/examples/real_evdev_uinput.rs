//! Capture and reading only of an own virtual keyboard in the test VM.
#![forbid(unsafe_code)]
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[path = "support/virtual_keyboards.rs"]
mod virtual_keyboards;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod linux {
    use crate::virtual_keyboards::{
        Outcome, Published, SYNC, check_counter, check_descriptor_closed, check_drained, failure,
        open_monotonic, raw, receive, unique_name,
    };
    use ffi_linux::StateKeyVirtual::{PressedKey, ReleasedResource};
    use ffi_linux::{CaptureInput, DeviceInput, Errno, EventInputRaw, count_reservations};
    use std::os::fd::{AsFd, AsRawFd};

    pub(super) fn execute() -> Outcome<()> {
        let started = read_start()?;
        let codes: Vec<u16> = (1..=31).chain([48]).collect();
        let mut own = Published::new(&unique_name("blindtext-prueba")?, &codes)?;
        let mut observer = open_monotonic(own.index)?;
        let mut capture = capture_alone(own.index)?;
        check_counter();
        send_letter(&mut own, &mut capture, started)?;
        check_drained(&mut observer, "prueba.captura_no_exclusiva")?;
        check_releases(&own, capture, observer)?;
        let index = own.index;
        check_removal(own)?;
        println!(
            "teclado propio event{index}: capacidades, captura exclusiva, 4 eventos exactos, CLOCK_MONOTONIC y cero reservas comprobados"
        );
        println!(
            "captura explícita/Drop, rechazo EBUSY, cierre FD y destrucción uinput comprobados"
        );
        Ok(())
    }

    /// When the test began, in the clock of the events.
    fn read_start() -> Outcome<u128> {
        let start = std::env::args().nth(1);
        Ok(start
            .ok_or_else(|| failure("prueba.reloj_ausente"))?
            .parse()?)
    }

    /// A released keyboard is no longer published.
    fn check_removal(own: Published) -> Outcome<()> {
        own.keyboard.release_resource()?;
        let is_published = own.path.try_exists()?;
        assert!(
            !is_published,
            "el teclado virtual siguió publicado tras liberar"
        );
        Ok(())
    }

    /// The four events of a letter, sent and read without reserving, and nothing after them.
    fn send_letter(own: &mut Published, capture: &mut CaptureInput, started: u128) -> Outcome<()> {
        let (outcome, reservations) = count_reservations(|| -> Outcome<[EventInputRaw; 4]> {
            own.send(30, PressedKey)?;
            own.send(30, ReleasedResource)?;
            assert_eq!(capture.read_from(&mut [])?, 0);
            let events = receive(capture)?;
            check_drained(capture, "prueba.eventos_de_mas")?;
            Ok(events)
        });
        let events = outcome?;
        assert_eq!(reservations, 0, "lectura/inyección reservó memoria Rust");
        let expected = [(1, 30, 1), SYNC, (1, 30, 0), SYNC];
        assert_eq!(events.each_ref().map(raw), expected);
        events
            .iter()
            .try_for_each(|event| check_clock(event, started))
    }

    /// The mark of the event belongs to the two minutes that follow the beginning of the test.
    fn check_clock(event: &EventInputRaw, started: u128) -> Outcome<()> {
        assert!((0..1_000_000).contains(&event.microseconds));
        let nanos = u128::try_from(event.seconds)? * 1_000_000_000
            + u128::try_from(event.microseconds)? * 1000;
        assert!(
            (started..started + 120_000_000_000).contains(&nanos),
            "marca fuera del reloj monotónico de la VM"
        );
        Ok(())
    }

    /// A capture of the keyboard, while which there cannot be another.
    fn capture_alone(index: u32) -> Outcome<CaptureInput> {
        let device = open_monotonic(index)?;
        assert!(device.capabilities().is_keyboard());
        let capture = device.capture_record()?;
        let other = DeviceInput::open_resource(index)?;
        let descriptor = other.as_fd().as_raw_fd();
        assert!(matches!(other.capture_record(), Err(Errno::BUSY)));
        check_descriptor_closed(descriptor);
        Ok(capture)
    }

    /// A capture ends when it is released and when it is dropped, and then another can begin.
    fn check_releases(own: &Published, capture: CaptureInput, other: DeviceInput) -> Outcome<()> {
        let descriptor = capture.as_fd().as_raw_fd();
        capture.release_resource()?;
        check_descriptor_closed(descriptor);
        let second = other.capture_record()?;
        let descriptor = second.as_fd().as_raw_fd();
        drop(second);
        check_descriptor_closed(descriptor);
        drop(own.capture()?);
        Ok(())
    }
}

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}
#[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
fn main() {}
