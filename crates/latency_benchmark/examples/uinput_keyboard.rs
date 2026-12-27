//! Record kernel monotonic timestamps from an isolated virtual keyboard.

#![forbid(unsafe_code)]

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod linux {
    use std::error::Error;
    use std::io::{self, Write};
    use std::time::{Duration, Instant};

    use ffi_linux::{
        CaptureInput, ConfigurationKeyboardVirtual, DeviceInput, EventInputRaw, InterestSocket,
        KeyboardVirtual, ResultEmptyingVirtual, StateKeyVirtual, wait_socket,
    };

    const INSERT: u16 = 110;
    const CAPS_LOCK: u16 = 58;
    const REPETITIONS: usize = 1_024;

    // Locate the event node while the virtual device is still owned.
    fn wait_node(keyboard: &KeyboardVirtual) -> io::Result<u32> {
        let device = format!("/sys/devices/virtual/input/{}", keyboard.sysname());
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            for entry in std::fs::read_dir(&device)? {
                if let Some(index) = entry?
                    .file_name()
                    .to_str()
                    .and_then(|name| name.strip_prefix("event"))
                    .and_then(|index| index.parse::<u32>().ok())
                    && std::path::Path::new(&format!("/dev/input/event{index}")).exists()
                {
                    return Ok(index);
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Err(io::Error::new(io::ErrorKind::TimedOut, "uinput.event_node"))
    }

    // Send one complete key report with bounded retries.
    fn transmit_message(
        keyboard: &mut KeyboardVirtual,
        key: u16,
        state: StateKeyVirtual,
    ) -> Result<(), Box<dyn Error>> {
        keyboard.enqueue_key(key, state)?;
        for _ in 0..32 {
            if keyboard.empty_pending()? == ResultEmptyingVirtual::CompleteItem {
                return Ok(());
            }
            std::thread::yield_now();
        }
        Err(io::Error::new(io::ErrorKind::TimedOut, "uinput.write").into())
    }

    // Read the matching kernel timestamp from the complete evdev report.
    fn receive_timestamp(
        capture: &mut CaptureInput,
        key: u16,
        state: StateKeyVirtual,
    ) -> Result<u128, Box<dyn Error>> {
        wait_socket(
            &*capture,
            InterestSocket::Reading,
            Instant::now() + Duration::from_secs(2),
        )?;
        let mut events = [EventInputRaw::default(); 3];
        if capture.read_from(&mut events)? != 2
            || (
                events[0].value_type,
                events[0].source_code,
                events[0].input_value,
            ) != (1, key, state as i32)
            || (
                events[1].value_type,
                events[1].source_code,
                events[1].input_value,
            ) != (0, 0, 0)
            || !(0..1_000_000).contains(&events[0].microseconds)
        {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "uinput.report").into());
        }
        Ok(u128::try_from(events[0].seconds)? * 1_000_000_000
            + u128::try_from(events[0].microseconds)? * 1_000)
    }

    // Write the press and release stamps for each selected key.
    fn write_samples(
        keyboard: &mut KeyboardVirtual,
        capture: &mut CaptureInput,
    ) -> Result<(), Box<dyn Error>> {
        let mut output = io::BufWriter::new(io::stdout().lock());
        writeln!(output, "sample,key_code,pressed_ns,released_ns")?;
        for sample in 1..=REPETITIONS {
            for key in [INSERT, CAPS_LOCK] {
                transmit_message(keyboard, key, StateKeyVirtual::PressedKey)?;
                let pressed = receive_timestamp(capture, key, StateKeyVirtual::PressedKey)?;
                transmit_message(keyboard, key, StateKeyVirtual::ReleasedResource)?;
                let released = receive_timestamp(capture, key, StateKeyVirtual::ReleasedResource)?;
                writeln!(output, "{sample},{key},{pressed},{released}")?;
            }
        }
        output.flush()?;
        Ok(())
    }

    // Grab only the new keyboard before sending either measured key.
    pub(super) fn execute() -> Result<(), Box<dyn Error>> {
        let configuration = ConfigurationKeyboardVirtual::new_instance(
            "BlindText benchmark",
            &[INSERT, CAPS_LOCK],
        )?;
        let mut keyboard = KeyboardVirtual::make(&configuration)?;
        let device = DeviceInput::open_resource(wait_node(&keyboard)?)?;
        device.set_clock_monotonic()?;
        let mut capture = device.capture_record()?;
        write_samples(&mut keyboard, &mut capture)?;
        capture.release_resource()?;
        keyboard.release_resource()?;
        Ok(())
    }
}

// Run the benchmark only where uinput and evdev are supported.
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}

// Other targets measure nothing, and say so.
#[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    Err("the keyboard is only measured on Linux".into())
}
