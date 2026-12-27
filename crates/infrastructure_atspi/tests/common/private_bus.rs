//! a private session `dbus-daemon` for the tests that need it (Linux only).

#![allow(dead_code, clippy::expect_used)]

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

/// a private session bus that is killed when dropped.
pub struct BusPrivate {
    child: Child,
    pub direction_value: String,
}

impl BusPrivate {
    pub fn new_item() -> Self {
        let mut child = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("hace falta dbus-daemon");
        let output_result = child.stdout.take().expect("salida del daemon");
        let mut direction_value = String::new();
        BufReader::new(output_result)
            .read_line(&mut direction_value)
            .expect("dirección del daemon");
        Self {
            child,
            direction_value: direction_value.trim().to_owned(),
        }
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
