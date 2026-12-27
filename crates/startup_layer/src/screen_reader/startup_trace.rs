//! Record opt-in startup timings on the service manager's monotonic clock.

use std::fs::OpenOptions;
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use ffi_linux::monotonic_micros;

// Keep startup-only marks separate from the reader's focus timing rings.
pub(super) struct StartupTrace {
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

    // Record when the selected voice is ready to accept speech.
    pub(super) fn voice_ready(&mut self) {
        self.voice_ready = monotonic_micros();
    }

    // Record when the AT-SPI connection is ready for discovery.
    pub(super) fn bus_connected(&mut self) {
        self.bus_connected = monotonic_micros();
    }

    // Share a single atomic mark with the PipeWire callback.
    pub(super) fn audio_probe(&self) -> AudioStartupProbe {
        AudioStartupProbe {
            ready: Arc::clone(&self.audio_ready),
            recorded: false,
        }
    }

    // Append one record at shutdown after the measured startup is complete.
    pub(super) fn finish(&self) -> io::Result<()> {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.file)?;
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

// Mark the first PipeWire request for frames without allocating or writing a file.
pub(super) struct AudioStartupProbe {
    ready: Arc<AtomicU64>,
    recorded: bool,
}

impl AudioStartupProbe {
    // Use the first callback as evidence that the stream can deliver audio.
    pub(super) fn mark(&mut self) {
        if !self.recorded {
            let time = u64::try_from(monotonic_micros()).unwrap_or_default();
            self.ready.store(time, Ordering::Release);
            self.recorded = true;
        }
    }
}
