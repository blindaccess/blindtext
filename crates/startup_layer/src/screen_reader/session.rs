//! Keep the service lifecycle on the same thread as the reader loop.

use std::io;
use std::io::Write as _;
use std::os::unix::process::CommandExt as _;
use std::process::Command;

use ffi_linux::{SignalTermination, SignalsTermination, name_a_thread};
use infrastructure_system::SystemdNotify;

use reader_loop::VoiceKey;
use reader_loop::surroundings::{Lifecycle, SessionEnd};

use super::startup_trace::StartupTrace;

// Preserve the core thread name used by the diagnostics.
const THREAD_CORE: &str = "hilo_nucleo";

/// Keep signals blocked through shutdown and process replacement.
pub struct ReaderSession {
    signals: SignalsTermination,
    manager: Option<SystemdNotify>,
    ready: bool,
    /// The processors of this process before any thread was pinned to one of them.
    #[cfg(target_os = "linux")]
    processors: Option<ffi_linux::MaskCpu>,
    pub startup_trace: Option<StartupTrace>,
}

impl ReaderSession {
    /// Block lifecycle signals before starting any reader workers.
    ///
    /// # Errors
    /// The signals cannot be blocked, or the thread has no name.
    pub fn new(manager: Option<SystemdNotify>) -> io::Result<Self> {
        name_a_thread(THREAD_CORE)?;
        Ok(Self {
            signals: SignalsTermination::install_project()?,
            manager,
            ready: false,
            #[cfg(target_os = "linux")]
            processors: ffi_linux::mask_of_thread().ok(),
            startup_trace: StartupTrace::from_environment(),
        })
    }

    /// Consume the service's failure marker before starting or reloading.
    #[must_use]
    pub fn take_failure_marker(&self) -> bool {
        self.manager.is_some()
            && std::env::var_os("RUNTIME_DIRECTORY").is_some_and(|directory| {
                let path = std::path::PathBuf::from(directory);
                path.is_absolute() && std::fs::remove_dir(path.join("recover-focus")).is_ok()
            })
    }

    /// Tell the service manager why the current run is ending.
    ///
    /// # Errors
    /// The service manager, or the file of the startup marks, does not take it.
    pub fn finish(&mut self, end: SessionEnd) -> io::Result<()> {
        self.ready = false;
        let notification = match (&mut self.manager, end) {
            (Some(manager), SessionEnd::Reload | SessionEnd::VoiceChosen) => manager.reloading(),
            (Some(manager), SessionEnd::Stop) => manager.stopping(),
            (None, _) => Ok(()),
        };
        if let Some(trace) = &self.startup_trace {
            trace.finish()?;
        }
        notification
    }

    /// Reload with a fresh process image for engines with process-wide state.
    pub fn reload(self, end: SessionEnd) -> io::Error {
        // the new process would take the processor of this thread for all that it may use
        #[cfg(target_os = "linux")]
        match self.processors.as_ref().map(ffi_linux::set_thread) {
            Some(Ok(())) => {}
            Some(Err(error)) => {
                let _ = writeln!(io::stderr(), "lector.afinidad: {error}");
            }
            None => {
                let _ = writeln!(io::stderr(), "lector.afinidad: unknown");
            }
        }
        let mut arguments = std::env::args_os();
        let mut command = Command::new("/proc/self/exe");
        if let Some(program) = arguments.next() {
            command.arg0(program);
        }
        let is_choice = end == SessionEnd::VoiceChosen;
        if let Some(value) = VoiceKey::of_environment().for_next(is_choice) {
            command.env(VoiceKey::VARIABLE, value);
        }
        let error = command.args(arguments).exec();
        drop(self);
        error
    }
}

impl Lifecycle for ReaderSession {
    // Keep the existing termination behavior for unmanaged readers.
    fn receive(&self) -> io::Result<Option<SessionEnd>> {
        Ok(self.signals.receive()?.map(|signal| match signal {
            SignalTermination::Hup if self.manager.is_some() => SessionEnd::Reload,
            _ => SessionEnd::Stop,
        }))
    }

    // Announce readiness once audio connects, then keep the watchdog current.
    fn check_service(&mut self, audio_connected: bool) -> io::Result<()> {
        if let Some(manager) = &mut self.manager {
            if self.ready {
                manager.tick()?;
            } else if audio_connected {
                manager.ready()?;
                self.ready = true;
            }
        }
        Ok(())
    }
}
