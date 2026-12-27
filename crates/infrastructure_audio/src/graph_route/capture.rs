//! Capture the graph off the core thread with bounded process lifetime.

use std::io::{self, Read};
use std::os::fd::AsFd;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ffi_linux::{Alarm, WaitEpoll, lower_thread_priority};

use super::{OutputRoute, classify_route};

const GRAPH_LIMIT: usize = 4 * 1024 * 1024;
const CAPTURE_TIMEOUT: Duration = Duration::from_millis(500);
const RETRY_DELAY: Duration = Duration::from_millis(150);
const CAPTURE_ATTEMPTS: usize = 3;
const GRAPH_READY: u64 = 1;
const CANCEL_READY: u64 = 2;

// Wake the graph wait and retain cancellation through cleanup.
struct ProbeCancellation {
    cancelled: AtomicBool,
    alarm: Alarm,
}

/// One bounded probe for the route of the current playback stream.
pub struct RouteProbe {
    cancellation: Arc<ProbeCancellation>,
    worker: Option<JoinHandle<OutputRoute>>,
}

impl RouteProbe {
    /// Start discovery without delaying the reader greeting or event loop.
    ///
    /// # Errors
    /// The cancellation signal or background worker could not be created.
    pub fn start() -> io::Result<Self> {
        let cancellation = Arc::new(ProbeCancellation {
            cancelled: AtomicBool::new(false),
            alarm: Alarm::new_item()?,
        });
        let stopping = Arc::clone(&cancellation);
        let worker = thread::Builder::new()
            .name("blindtext-route".into())
            .spawn(move || probe_route(&stopping))?;
        Ok(Self {
            cancellation,
            worker: Some(worker),
        })
    }

    /// Retrieve a finished result once without blocking the core thread.
    pub fn poll(&mut self) -> Option<OutputRoute> {
        if !self.worker.as_ref()?.is_finished() {
            return None;
        }
        Some(self.worker.take()?.join().unwrap_or(OutputRoute::Unknown))
    }
}

impl Drop for RouteProbe {
    // Reap the worker, including when the reader exits while the probe is running.
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            self.cancellation.cancelled.store(true, Ordering::Release);
            let _ = self.cancellation.alarm.wake();
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}

// Allow a newly connected stream a short interval to acquire its links.
fn probe_route(cancellation: &ProbeCancellation) -> OutputRoute {
    // Let the core and audio workers keep their CPU turns during discovery.
    if lower_thread_priority().is_err() {
        return OutputRoute::Unknown;
    }
    for _ in 0..CAPTURE_ATTEMPTS {
        if cancellation.cancelled.load(Ordering::Acquire) {
            break;
        }
        let route = capture_graph(cancellation).map_or(OutputRoute::Unknown, |data| {
            classify_route(&data, std::process::id())
        });
        if route != OutputRoute::Unknown {
            return route;
        }
        thread::park_timeout(RETRY_DELAY);
    }
    OutputRoute::Unknown
}

// Reap the child even when the output is too large, late or unreadable.
fn capture_graph(cancellation: &ProbeCancellation) -> Option<Vec<u8>> {
    let mut child = Command::new("pw-dump")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + CAPTURE_TIMEOUT;
    let data = child
        .stdout
        .take()
        .and_then(|output| read_graph(output, cancellation, deadline));
    if data.is_some() && child_finished(&mut child, &cancellation.cancelled, deadline) {
        return data;
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

// Drain the pipe under an absolute deadline and reject oversized snapshots.
fn read_graph(
    mut output: impl Read + AsFd,
    cancellation: &ProbeCancellation,
    deadline: Instant,
) -> Option<Vec<u8>> {
    let mut events = WaitEpoll::new_item().ok()?;
    events.add_to_end(&output, GRAPH_READY, false).ok()?;
    events
        .add_to_end(&cancellation.alarm, CANCEL_READY, false)
        .ok()?;
    let mut data = Vec::new();
    let mut buffer = [0_u8; 8192];
    while wait_for_graph(&mut events, cancellation, deadline) {
        let amount = output.read(&mut buffer).ok()?;
        if amount == 0 {
            return Some(data);
        }
        if data.len() + amount > GRAPH_LIMIT {
            return None;
        }
        data.extend_from_slice(&buffer[..amount]);
    }
    None
}

// Check cancellation first when both descriptors become ready.
fn wait_for_graph(
    events: &mut WaitEpoll,
    cancellation: &ProbeCancellation,
    deadline: Instant,
) -> bool {
    while Instant::now() < deadline && !cancellation.cancelled.load(Ordering::Acquire) {
        let Ok(ready) =
            events.wait_until_ready(Some(deadline.saturating_duration_since(Instant::now())))
        else {
            break;
        };
        if ready.iter().any(|event| event.token == CANCEL_READY) {
            break;
        }
        if !ready.is_empty() {
            return true;
        }
    }
    false
}

// Observe the exit status without exceeding the capture deadline.
fn child_finished(child: &mut Child, cancelled: &AtomicBool, deadline: Instant) -> bool {
    while Instant::now() < deadline && !cancelled.load(Ordering::Acquire) {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => thread::park_timeout(Duration::from_millis(5)),
            Err(_) => return false,
        }
    }
    false
}

#[cfg(test)]
mod test_suite {
    use std::io::Write;
    use std::os::unix::net::UnixStream;

    use super::*;

    // A pending cancellation takes precedence over already readable graph data.
    #[test]
    fn graph_wait_prioritizes_cancellation() -> io::Result<()> {
        let (reader, mut writer) = UnixStream::pair()?;
        writer.write_all(b"graph")?;
        drop(writer);
        let cancellation = ProbeCancellation {
            cancelled: AtomicBool::new(false),
            alarm: Alarm::new_item()?,
        };
        cancellation.alarm.wake()?;
        assert!(read_graph(reader, &cancellation, Instant::now() + CAPTURE_TIMEOUT).is_none());
        Ok(())
    }
}
