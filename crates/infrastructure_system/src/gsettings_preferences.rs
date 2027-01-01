//! Adapter of `SettingsSession` with the `gsettings` tool, without a shell and with a deadline
//! (f04.005).
//!
//! This is a rare operation outside the fast path: one process is launched per read or write. The
//! arguments are fixed (schema and key come from `KeySetting`, the value is `true` or `false`), so
//! nothing from outside reaches the command line.

use std::io::{self, Read as _};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use application_layer::{ErrorSettings, SettingsSession};
use domain::KeySetting;

/// Default deadline for each order.
pub const TIMEOUT_GSETTINGS: Duration = Duration::from_secs(5);
/// The output of `gsettings get` for a boolean fits easily.
const MAXIMUM_OUTPUT: usize = 256;
const PAUSE_POLLING: Duration = Duration::from_millis(5);

/// Result of a finished order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputOrder {
    pub win: bool,
    pub output_result: String,
}

/// Runs a program with fixed arguments; replaced in tests.
pub trait ExecutorOrder {
    /// # Errors
    /// `Deadline` if it does not finish in time, `NoAvailable` if the program does not exist, `Failure`
    /// if it cannot be launched or read.
    fn execute(&self, program: &str, call_arguments: &[&str])
    -> Result<OutputOrder, ErrorSettings>;

    /// Runs a program whose output says nothing, and tells whether it succeeded.
    ///
    /// # Errors
    /// The same ones as [`Self::execute`].
    fn run(&self, program: &str, call_arguments: &[&str]) -> Result<bool, ErrorSettings> {
        self.execute(program, call_arguments)
            .map(|output| output.win)
    }
}

/// Real executor: `std::process::Command` without a shell and with a deadline.
#[derive(Debug, Clone, Copy)]
pub struct ExecutorProcess {
    pub deadline: Duration,
}

impl Default for ExecutorProcess {
    fn default() -> Self {
        Self {
            deadline: TIMEOUT_GSETTINGS,
        }
    }
}

impl ExecutorOrder for ExecutorProcess {
    fn execute(
        &self,
        program: &str,
        call_arguments: &[&str],
    ) -> Result<OutputOrder, ErrorSettings> {
        // A socket is read without waiting, so another process that holds the other end blocks
        // nobody, and it has nowhere to write once this end is closed.
        let (output, written) = UnixStream::pair().map_err(|_| ErrorSettings::Failure)?;
        output
            .set_nonblocking(true)
            .map_err(|_| ErrorSettings::Failure)?;
        let mut answer = Answer::new(output);
        let win = self.wait_for(program, call_arguments, OwnedFd::from(written), &mut answer)?;
        let output_result = answer.text().ok_or(ErrorSettings::Failure)?;
        Ok(OutputOrder { win, output_result })
    }

    fn run(&self, program: &str, call_arguments: &[&str]) -> Result<bool, ErrorSettings> {
        self.wait_for(program, call_arguments, Stdio::null(), &mut Silence)
    }
}

impl ExecutorProcess {
    // Run a program to its end, but not after the limit of time nor once its answer is too long.
    fn wait_for(
        &self,
        program: &str,
        call_arguments: &[&str],
        output: impl Into<Stdio>,
        answer: &mut impl Listener,
    ) -> Result<bool, ErrorSettings> {
        let mut child = Command::new(program)
            .args(call_arguments)
            .stdin(Stdio::null())
            .stdout(output)
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| match error.kind() {
                io::ErrorKind::NotFound => ErrorSettings::NoAvailable,
                _ => ErrorSettings::Failure,
            })?;
        let status = follow(&mut child, answer, Instant::now() + self.deadline);
        status
            .inspect_err(|_| {
                let _ = child.kill();
                let _ = child.wait();
            })
            .map(|status| status.success())
    }
}

/// Whoever hears what a program says while it runs.
trait Listener {
    /// Takes what is there now, and tells whether it is still within the limit.
    fn hear(&mut self) -> bool;
}

/// Nobody hears a program that writes to nowhere.
struct Silence;

impl Listener for Silence {
    fn hear(&mut self) -> bool {
        true
    }
}

/// The beginning of what a program says.
struct Answer {
    source: UnixStream,
    bytes: Vec<u8>,
}

impl Answer {
    fn new(source: UnixStream) -> Self {
        let bytes = Vec::with_capacity(MAXIMUM_OUTPUT);
        Self { source, bytes }
    }

    fn text(self) -> Option<String> {
        String::from_utf8(self.bytes).ok()
    }
}

impl Listener for Answer {
    fn hear(&mut self) -> bool {
        let mut block = [0; MAXIMUM_OUTPUT];
        while self.bytes.len() <= MAXIMUM_OUTPUT {
            match self.source.read(&mut block) {
                Ok(0) => return true,
                Ok(length) => self.bytes.extend_from_slice(&block[..length]),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return error.kind() == io::ErrorKind::WouldBlock,
            }
        }
        false
    }
}

// Hear a program until it ends. What it wrote before its end is there by then.
fn follow(
    child: &mut Child,
    answer: &mut impl Listener,
    upper_bound: Instant,
) -> Result<ExitStatus, ErrorSettings> {
    loop {
        let ended = child.try_wait().map_err(|_| ErrorSettings::Failure)?;
        if !answer.hear() {
            return Err(ErrorSettings::Failure);
        }
        match ended {
            Some(status) => return Ok(status),
            None if Instant::now() < upper_bound => thread::sleep(PAUSE_POLLING),
            None => return Err(ErrorSettings::Deadline),
        }
    }
}

/// `SettingsSession` over `gsettings get` and `gsettings set`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SettingsGsettings<E: ExecutorOrder = ExecutorProcess> {
    executor: E,
}

impl<E: ExecutorOrder> SettingsGsettings<E> {
    #[must_use]
    pub const fn with_executor(executor: E) -> Self {
        Self { executor }
    }
}

impl<E: ExecutorOrder> SettingsSession for SettingsGsettings<E> {
    fn read_from(&self, keycode: KeySetting) -> Result<bool, ErrorSettings> {
        let output_result = self
            .executor
            .execute("gsettings", &["get", keycode.schema(), keycode.keycode()])?;
        if !output_result.win {
            return Err(ErrorSettings::Failure);
        }
        match output_result.output_result.trim() {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(ErrorSettings::ValueUnexpected),
        }
    }

    fn author(&self, keycode: KeySetting, value: bool) -> Result<(), ErrorSettings> {
        let text = if value { "true" } else { "false" };
        let has_written = self.executor.run(
            "gsettings",
            &["set", keycode.schema(), keycode.keycode(), text],
        )?;
        if has_written {
            Ok(())
        } else {
            Err(ErrorSettings::Failure)
        }
    }
}

#[cfg(test)]
mod test_suite {
    use std::cell::RefCell;

    use super::*;

    /// Responds with a fixed output and stores the orders received.
    struct Record {
        response: Result<OutputOrder, ErrorSettings>,
        received_items: RefCell<Vec<Vec<String>>>,
    }

    impl Record {
        fn with(win: bool, output_result: &str) -> Self {
            Self {
                response: Ok(OutputOrder {
                    win,
                    output_result: output_result.to_owned(),
                }),
                received_items: RefCell::new(Vec::new()),
            }
        }
    }

    impl ExecutorOrder for Record {
        fn execute(
            &self,
            program: &str,
            call_arguments: &[&str],
        ) -> Result<OutputOrder, ErrorSettings> {
            let mut order = vec![program.to_owned()];
            order.extend(call_arguments.iter().map(|a| (*a).to_owned()));
            self.received_items.borrow_mut().push(order);
            self.response.clone()
        }
    }

    #[test]
    fn reads_true_and_false_with_fixed_arguments() {
        let settings = SettingsGsettings::with_executor(Record::with(true, "true\n"));
        assert_eq!(
            settings.read_from(KeySetting::ToolkitAccessibility),
            Ok(true)
        );
        assert_eq!(
            settings.executor.received_items.borrow()[0],
            [
                "gsettings",
                "get",
                "org.gnome.desktop.interface",
                "toolkit-accessibility"
            ]
        );
        let settings = SettingsGsettings::with_executor(Record::with(true, "false\n"));
        assert_eq!(
            settings.read_from(KeySetting::ScreenReaderEnabled),
            Ok(false)
        );
    }

    #[test]
    fn unusual_output_and_error_codes_are_not_taken_at_face_value() {
        let unusual = SettingsGsettings::with_executor(Record::with(true, "uint32 3\n"));
        assert_eq!(
            unusual.read_from(KeySetting::ToolkitAccessibility),
            Err(ErrorSettings::ValueUnexpected)
        );
        let poor = SettingsGsettings::with_executor(Record::with(false, ""));
        assert_eq!(
            poor.read_from(KeySetting::ToolkitAccessibility),
            Err(ErrorSettings::Failure)
        );
    }

    #[test]
    fn writes_set_and_value_as_text() {
        let settings = SettingsGsettings::with_executor(Record::with(true, ""));
        settings
            .author(KeySetting::ScreenReaderEnabled, true)
            .unwrap();
        settings
            .author(KeySetting::ScreenReaderEnabled, false)
            .unwrap();
        let received_items = settings.executor.received_items.borrow();
        assert_eq!(
            received_items[0],
            [
                "gsettings",
                "set",
                "org.gnome.desktop.a11y.applications",
                "screen-reader-enabled",
                "true"
            ]
        );
        assert_eq!(received_items[1][4], "false");
    }

    #[test]
    fn timeout_or_missing_program_error_is_propagated() {
        let mut registration = Record::with(true, "");
        registration.response = Err(ErrorSettings::Deadline);
        let settings = SettingsGsettings::with_executor(registration);
        assert_eq!(
            settings.author(KeySetting::ToolkitAccessibility, true),
            Err(ErrorSettings::Deadline)
        );
    }

    #[cfg(unix)]
    #[test]
    fn real_executor_cuts_off_after_timeout() {
        let executor = ExecutorProcess {
            deadline: Duration::from_millis(100),
        };
        let startup_state = Instant::now();
        assert_eq!(
            executor.execute("sleep", &["5"]),
            Err(ErrorSettings::Deadline)
        );
        assert!(startup_state.elapsed() < Duration::from_secs(3));
    }

    // A program that never stops writing ends as soon as its answer is too long.
    #[cfg(unix)]
    #[test]
    fn an_endless_output_is_refused_before_the_deadline() {
        let start = Instant::now();
        assert_eq!(
            ExecutorProcess::default().execute("yes", &[]),
            Err(ErrorSettings::Failure)
        );
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    // The program ends at once, and another one that it started and keeps its output changes nothing.
    #[cfg(unix)]
    #[test]
    fn an_output_that_stays_open_is_not_waited_for() {
        // the other program ends when the file goes away, long after any limit of the first one
        let folder = tempfile::tempdir().unwrap();
        let held = folder.path().join("held");
        std::fs::write(&held, "").unwrap();
        let waits = "i=0; while [ -e \"$1\" ] && [ $i -lt 600 ]; do sleep 0.1; i=$((i + 1)); done";
        let script = format!("echo true; ({waits}) &");
        let executor = ExecutorProcess {
            deadline: Duration::from_secs(20),
        };
        let start = Instant::now();
        let answer = executor.execute("sh", &["-c", &script, "sh", held.to_str().unwrap()]);
        assert!(start.elapsed() < executor.deadline);
        std::fs::remove_file(&held).unwrap();
        assert_eq!(
            answer,
            Ok(OutputOrder {
                win: true,
                output_result: "true\n".to_owned(),
            })
        );
        // what comes after an answer is not a part of it, however late it is noticed
        let padded = "printf 'true%252s\\nfalse' ''";
        assert_eq!(
            executor.execute("sh", &["-c", padded]),
            Err(ErrorSettings::Failure)
        );
    }

    // Nobody reads what a program without an answer writes, however much and however late it is.
    #[cfg(unix)]
    #[test]
    fn an_output_that_nobody_wants_has_no_limit() {
        let executor = ExecutorProcess {
            deadline: Duration::from_secs(20),
        };
        let long = ["-c", "sleep 0.15; yes | head -c 1000000"];
        assert_eq!(executor.run("sh", &long), Ok(true));
        assert_eq!(executor.execute("sh", &long), Err(ErrorSettings::Failure));
        assert_eq!(executor.run("false", &[]), Ok(false));
    }

    #[cfg(unix)]
    #[test]
    fn real_executor_returns_output_and_status() {
        let executor = ExecutorProcess::default();
        let well = executor.execute("echo", &["true"]).unwrap();
        assert!(well.win);
        assert_eq!(well.output_result.trim(), "true");
        assert!(!executor.execute("false", &[]).unwrap().win);
        assert_eq!(
            executor.execute("blindtext-no-existe-este-programa", &[]),
            Err(ErrorSettings::NoAvailable)
        );
    }
}
