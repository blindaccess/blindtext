//! evdev state only from its own uinput, captured before emitting. The counter measures Rust
//! allocations of the thread; it does not measure the kernel's, nor latency. The explicit
//! duplication is a probe: it is left outside the production RAII close.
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
        Outcome, Published, SYNC, check_counter, check_descriptor_closed, failure, raw, receive,
        require, unique_name, wait_removal,
    };
    use ffi_linux::StateKeyVirtual::{PressedKey, ReleasedResource};
    use ffi_linux::{
        CaptureInput, DeviceInput, Errno, ErrorReadingInput, EventInputRaw, count_reservations,
    };
    use std::fs::File;
    use std::io::{self, Read};
    use std::os::fd::{AsFd, AsRawFd};

    pub(super) fn execute() -> Outcome<()> {
        let codes: Vec<u16> = (1..=31).chain([48]).collect();
        let mut own = Published::new(&unique_name("blindtext-estado")?, &codes)?;
        let passive = DeviceInput::open_resource(own.index)?;
        let mut capture = capture_idle(own.index)?;
        check_global_state(&mut own, &passive, &mut capture)?;
        let mut capture = check_race(&mut own, capture)?;
        remnants(&mut capture)?;
        check_full_cycle(&mut own, &mut capture)?;
        let index = own.index;
        check_removal(own, capture)?;
        println!("estado propio event{index}: global, purga por cliente y ENODEV comprobados");
        println!("carrera reproducida: observador externo retenido con snapshot vacío");
        println!("control EVIOCGKEY sin reservas Rust; no mide reservas ni esperas del kernel");
        Ok(())
    }

    fn without_reservations<T>(operation: impl FnOnce() -> Result<T, Errno>) -> Outcome<T> {
        let (outcome, reservations) = count_reservations(operation);
        require(reservations == 0, "estado.control_reservo_memoria_rust")?;
        Ok(outcome?)
    }

    /// The capture of a keyboard that has no key down.
    fn capture_idle(index: u32) -> Outcome<CaptureInput> {
        let device = DeviceInput::open_resource(index)?;
        require(device.capabilities().is_keyboard(), "estado.capacidades")?;
        let mut capture = device.capture_record()?;
        check_counter();
        check_all_released(&mut capture, "estado.origen_no_neutro")?;
        Ok(capture)
    }

    /// A pending full cycle also disappears from this queue when queried.
    fn check_full_cycle(own: &mut Published, capture: &mut CaptureInput) -> Outcome<()> {
        own.send(30, PressedKey)?;
        own.send(30, ReleasedResource)?;
        check_all_released(capture, "estado.ciclo_no_vacio")?;
        remnants(capture)
    }

    fn check_all_released(capture: &mut CaptureInput, code: &'static str) -> Outcome<()> {
        let state = without_reservations(|| capture.synchronize_state_keys())?;
        require(!state.there_is_pressed(), code)
    }

    /// Another opening sees the global state, but does not purge the captured queue.
    fn check_global_state(
        own: &mut Published,
        passive: &DeviceInput,
        capture: &mut CaptureInput,
    ) -> Outcome<()> {
        own.send(30, PressedKey)?;
        let state = without_reservations(|| passive.synchronize_state_keys())?;
        require(state.is_pressed(30), "estado.global")?;
        check_press(capture, 30)?;
        own.send(30, ReleasedResource)?;
        check_all_released(capture, "estado.release_no_reflejado")?;
        remnants(capture)
    }

    fn check_press(capture: &mut CaptureInput, code: u16) -> Outcome<()> {
        let events = receive::<2>(capture)?;
        let is_press = events.each_ref().map(raw) == [(1, code, 1), SYNC];
        require(is_press, "estado.par_inesperado")
    }

    /// A client that stays after UNGRAB never sees the release: the next capture does. Returns
    /// that capture.
    fn check_race(own: &mut Published, mut capture: CaptureInput) -> Outcome<CaptureInput> {
        own.send(48, PressedKey)?;
        check_press(&mut capture, 48)?;
        let descriptor = capture.as_fd().as_raw_fd();
        // A client is kept only to reproduce the race.
        let mut observer = File::from(capture.as_fd().try_clone_to_owned()?);
        capture.release_resource()?;
        check_descriptor_closed(descriptor);
        let mut capture = DeviceInput::open_resource(own.index)?.capture_record()?;
        // The release is emitted under the second capture; never to the desktop.
        own.send(48, ReleasedResource)?;
        check_all_released(&mut capture, "estado.segundo_up")?;
        remnants_observer(&mut observer)?;
        Ok(capture)
    }

    /// The state of a device that is gone is an error, and its capture closes.
    fn check_removal(own: Published, capture: CaptureInput) -> Outcome<()> {
        own.keyboard.release_resource()?;
        wait_removal(&own.path)?;
        let is_gone = capture.synchronize_state_keys() == Err(Errno::NODEV);
        require(is_gone, "estado.retiro_sin_enodev")?;
        let descriptor = capture.as_fd().as_raw_fd();
        drop(capture);
        check_descriptor_closed(descriptor);
        Ok(())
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
                        events[..quantity].iter().all(|event| raw(event) == SYNC),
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

    /// The queue of the old client holds only marks of synchronization.
    fn remnants_observer(observer: &mut File) -> Outcome<()> {
        let mut bytes = [0_u8; 24 * 64];
        let mut total = 0;
        for _ in 0..32 {
            require(total < 64, "estado.observador_excedido")?;
            match observer.read(&mut bytes[..24 * (64 - total)]) {
                Ok(0) => return Err(failure("estado.observador_fin").into()),
                Ok(quantity) => total += count_marks(&bytes[..quantity])?,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error.into()),
            }
        }
        Err(failure("estado.observador_sin_limite").into())
    }

    /// How many whole events there are, whose type and code have to be zero.
    fn count_marks(bytes: &[u8]) -> Outcome<usize> {
        let (events, remainder) = bytes.as_chunks::<24>();
        require(remainder.is_empty(), "estado.observador_parcial")?;
        let are_marks = events.iter().all(|event| event[16..20] == [0; 4]);
        require(are_marks, "estado.release_no_perdido")?;
        Ok(events.len())
    }
}

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}
#[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
fn main() {}
