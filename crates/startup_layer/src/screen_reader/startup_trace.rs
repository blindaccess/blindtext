//! Record opt-in startup timings on the service manager's monotonic clock.

use std::io::{self, Seek as _, SeekFrom, Write as _};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use ffi_linux::{monotonic_micros, open_only_name};
use infrastructure_voice_output::EachCall;

/// Keep startup-only marks separate from the reader's focus timing rings.
pub struct StartupTrace {
    file: PathBuf,
    started: i128,
    voice_ready: i128,
    bus_connected: i128,
    audio_ready: Arc<AtomicU64>,
}

impl StartupTrace {
    // Allocate instrumentation only when the startup fixture requests it.
    pub(super) fn from_environment() -> Option<Self> {
        Some(Self {
            file: std::env::var_os("BLINDTEXT_STARTUP_MARKS")?.into(),
            started: monotonic_micros(),
            voice_ready: 0,
            bus_connected: 0,
            audio_ready: Arc::new(AtomicU64::new(0)),
        })
    }

    /// Record when the selected voice is ready to accept speech.
    pub fn voice_ready(&mut self) {
        self.voice_ready = monotonic_micros();
    }

    /// Record when the AT-SPI connection is ready for discovery.
    pub fn bus_connected(&mut self) {
        self.bus_connected = monotonic_micros();
    }

    /// Share a single atomic mark with the `PipeWire` callback.
    pub fn audio_probe(&self) -> EachCall {
        let mut probe = AudioStartupProbe {
            ready: Arc::clone(&self.audio_ready),
            recorded: false,
        };
        Box::new(move || probe.mark())
    }

    // Append one record at shutdown. A pipe that nobody reads must not hold the reader.
    pub(super) fn finish(&self) -> io::Result<()> {
        let mut file = open_only_name(&self.file)?;
        file.seek(SeekFrom::End(0))?;
        writeln!(
            file,
            "{}\t{}\t{}\t{}",
            self.started,
            self.voice_ready,
            self.audio_ready.load(Ordering::Acquire),
            self.bus_connected,
        )
    }
}

/// Mark the first `PipeWire` request for frames without allocating or writing a file.
struct AudioStartupProbe {
    ready: Arc<AtomicU64>,
    recorded: bool,
}

impl AudioStartupProbe {
    // Use the first callback as evidence that the stream can deliver audio.
    fn mark(&mut self) {
        if !self.recorded {
            let time = u64::try_from(monotonic_micros()).unwrap_or_default();
            self.ready.store(time, Ordering::Release);
            self.recorded = true;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use std::process::Command;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use super::*;

    fn trace(file: PathBuf) -> StartupTrace {
        StartupTrace {
            file,
            started: 1,
            voice_ready: 2,
            bus_connected: 4,
            audio_ready: Arc::new(AtomicU64::new(3)),
        }
    }

    // Each run adds its line, and a pipe without a reader gives an error instead of a wait.
    #[test]
    fn the_record_never_holds_the_end_of_the_reader() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("marks");
        for _ in 0..2 {
            trace(file.clone()).finish().unwrap();
        }
        assert_eq!(std::fs::read(&file).unwrap(), b"1\t2\t3\t4\n1\t2\t3\t4\n");
        // a document that has this other name keeps its bytes
        let (document, link) = (folder.path().join("document"), folder.path().join("link"));
        std::fs::write(&document, "mine").unwrap();
        std::fs::hard_link(&document, &link).unwrap();
        assert!(trace(link).finish().is_err());
        assert_eq!(std::fs::read(&document).unwrap(), b"mine");
        let pipe = folder.path().join("pipe");
        let made = Command::new("mkfifo").arg(&pipe).status().unwrap();
        assert!(made.success());
        let (answer, answered) = channel();
        std::thread::spawn(move || answer.send(trace(pipe).finish().is_err()));
        assert_eq!(answered.recv_timeout(Duration::from_secs(2)), Ok(true));
    }
}
