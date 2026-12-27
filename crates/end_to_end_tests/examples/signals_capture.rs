//! Partial probe: signals and release of EVIOCGRAB over our own uinput. The sysfs validation avoids
//! physical devices; it is not product authorization.
#![forbid(unsafe_code)]

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[path = "support/virtual_keyboards.rs"]
mod virtual_keyboards;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod linux {
    use super::virtual_keyboards::{file_path, make, wait_node};
    use ffi_linux::{DeviceInput, Errno, SignalsTermination, WaitEpoll};
    use std::error::Error;
    use std::io::{self, BufRead, BufReader, Write};
    use std::path::Path;
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc;
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    type Outcome<T> = Result<T, Box<dyn Error>>;

    pub fn execute() -> Outcome<()> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if let [operation_mode, item_index, sysname, object_name] = args.as_slice()
            && operation_mode == "--hijo"
        {
            return child(item_index.parse()?, sysname, object_name);
        }
        if !args.is_empty() {
            return Err(io::Error::other("argumentos inválidos").into());
        }
        let object_name = format!(
            "blindtext-senales-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        );
        let keyboard = make(&object_name, &(1..=31).collect::<Vec<_>>())?;
        let item_index = wait_node(&file_path(&keyboard))?;
        for event_signal in ["HUP", "INT", "QUIT", "TERM", "KILL"] {
            inspect_state(item_index, keyboard.sysname(), &object_name, event_signal)?;
        }
        drop(keyboard);
        println!(
            "HUP, INT, QUIT y TERM: cierre normal; KILL: liberación por cierre del kernel; solo uinput propio"
        );
        Ok(())
    }

    fn validate_device(item_index: u32, sysname: &str, object_name: &str) -> Outcome<()> {
        let number = sysname.strip_prefix("input").unwrap_or("");
        if number.is_empty()
            || !number.bytes().all(|b| b.is_ascii_digit())
            || !object_name.starts_with("blindtext-senales-")
        {
            return Err(io::Error::other("identidad virtual inválida").into());
        }
        let file_path = Path::new("/sys/devices/virtual/input").join(sysname);
        let event = format!("/sys/class/input/event{item_index}/device");
        if std::fs::canonicalize(event)? != file_path
            || std::fs::read_to_string(file_path.join("name"))?.trim_end() != object_name
        {
            return Err(io::Error::other("dispositivo ajeno a la sonda").into());
        }
        Ok(())
    }

    fn child(item_index: u32, sysname: &str, object_name: &str) -> Outcome<()> {
        let signals = SignalsTermination::install_project()?;
        validate_device(item_index, sysname, object_name)?;
        let capture = DeviceInput::open_resource(item_index)?.capture_record()?;
        let mut wait_period = WaitEpoll::new_item()?;
        wait_period.add_to_end(&signals, 1, false)?;
        println!("capturado");
        io::stdout().flush()?;
        wait_signal(&mut wait_period, &signals)?;
        drop(capture);
        signals.restore()?;
        Ok(())
    }

    fn wait_signal(wait_period: &mut WaitEpoll, signals: &SignalsTermination) -> Outcome<()> {
        let upper_bound = Instant::now() + Duration::from_secs(10);
        loop {
            let remaining = upper_bound.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(io::Error::other("plazo de hijo agotado").into());
            }
            let ready_items = wait_period.wait_until_ready(Some(remaining))?;
            if ready_items.iter().any(|input_event| input_event.token == 1)
                && signals.receive()?.is_some()
            {
                return Ok(());
            }
        }
    }

    struct ChildNode {
        procedure: Child,
        reader: Option<JoinHandle<()>>,
    }

    impl Drop for ChildNode {
        fn drop(&mut self) {
            let _ = self.procedure.kill();
            let _ = self.procedure.wait();
            if let Some(reader) = self.reader.take() {
                let _ = reader.join();
            }
        }
    }

    fn fire(item_index: u32, sysname: &str, object_name: &str) -> Outcome<ChildNode> {
        let procedure = Command::new(std::env::current_exe()?)
            .args(["--hijo", &item_index.to_string(), sysname, object_name])
            .stdout(Stdio::piped())
            .spawn()?;
        let mut child = ChildNode {
            procedure,
            reader: None,
        };
        let output_result = child
            .procedure
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("sin stdout"))?;
        let (sent_message, reception) = mpsc::channel();
        child.reader = Some(std::thread::spawn(move || {
            let mut text_line = String::new();
            let outcome = BufReader::new(output_result)
                .read_line(&mut text_line)
                .map(|_| text_line);
            let _ = sent_message.send(outcome);
        }));
        let text_line = reception.recv_timeout(Duration::from_secs(5))??;
        if text_line.trim() != "capturado" {
            return Err(io::Error::other("hijo no confirmó captura").into());
        }
        Ok(child)
    }

    fn inspect_state(
        item_index: u32,
        sysname: &str,
        object_name: &str,
        event_signal: &str,
    ) -> Outcome<()> {
        let mut child = fire(item_index, sysname, object_name)?;
        validate_device(item_index, sysname, object_name)?;
        let busy = DeviceInput::open_resource(item_index)?.capture_record();
        if !matches!(busy, Err(Errno::BUSY)) {
            return Err(io::Error::other("captura no exclusiva").into());
        }
        finish_child(&mut child.procedure, event_signal)?;
        validate_device(item_index, sysname, object_name)?;
        drop(DeviceInput::open_resource(item_index)?.capture_record()?);
        Ok(())
    }

    fn finish_child(child: &mut Child, event_signal: &str) -> Outcome<()> {
        let current_status = Command::new("kill")
            .args(["-s", event_signal, &child.id().to_string()])
            .status()?;
        if !current_status.success() {
            return Err(io::Error::other("no se pudo enviar señal").into());
        }
        verify_state(wait_child(child)?, event_signal)
    }

    fn verify_state(current_status: std::process::ExitStatus, event_signal: &str) -> Outcome<()> {
        if event_signal == "KILL" {
            use std::os::unix::process::ExitStatusExt;
            if current_status.signal() != Some(9) {
                return Err(io::Error::other("KILL no terminó el hijo").into());
            }
        } else if !current_status.success() {
            return Err(io::Error::other("salida no limpia").into());
        }
        Ok(())
    }

    fn wait_child(child: &mut Child) -> Outcome<std::process::ExitStatus> {
        let upper_bound = Instant::now() + Duration::from_secs(5);
        while Instant::now() < upper_bound {
            if let Some(current_status) = child.try_wait()? {
                return Ok(current_status);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Err(io::Error::other("hijo no terminó").into())
    }
}

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}

#[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
fn main() {}
