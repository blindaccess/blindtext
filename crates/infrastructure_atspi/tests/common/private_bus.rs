//! a private session `dbus-daemon` for the tests that need it (Linux only).

#![allow(dead_code, clippy::expect_used)]

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

/// Time for the daemon to say its address.
const STARTUP: Duration = Duration::from_secs(10);

/// a private session bus that is killed when dropped.
pub struct BusPrivate {
    child: Child,
    pub direction_value: String,
}

impl BusPrivate {
    pub fn new_item() -> Self {
        let mut daemon = Command::new("dbus-daemon");
        daemon.args(["--session", "--nofork", "--print-address=1"]);
        Self::start(&mut daemon, STARTUP).expect("dirección del daemon")
    }

    /// Starts a daemon. One that does not say its address in time is killed.
    fn start(daemon: &mut Command, limit: Duration) -> Option<Self> {
        let child = daemon.stdout(Stdio::piped()).spawn();
        let mut bus = Self {
            child: child.expect("hace falta dbus-daemon"),
            direction_value: String::new(),
        };
        let output_result = bus.child.stdout.take()?;
        let (said, heard) = channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            let read = BufReader::new(output_result).read_line(&mut line);
            let _ = said.send(read.map(|_| line));
        });
        let line = heard.recv_timeout(limit).ok()?.ok()?;
        line.trim().clone_into(&mut bus.direction_value);
        (!bus.direction_value.is_empty()).then_some(bus)
    }
}

impl BusPrivate {
    /// kills the daemon and waits for its exit: open connections are cut.
    pub fn terminate_process(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for BusPrivate {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn a_daemon_without_an_address_is_not_waited_for() {
    for script in [
        "exec sleep 60",
        "echo; exec sleep 60",
        "printf '\\377\\n'; exec sleep 60",
    ] {
        let mut daemon = Command::new("sh");
        daemon.args(["-c", script]);
        let started = Instant::now();
        assert!(BusPrivate::start(&mut daemon, Duration::from_millis(300)).is_none());
        // far below the sleep, which a wait without a limit would have to sit out
        assert!(started.elapsed() < Duration::from_secs(30), "{script}");
    }
}
