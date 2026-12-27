//! Choose one playback owner at startup and join it before shutdown.

use std::error::Error;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ffi_pipewire::{
    ConfigurationOutput, ErrorLoad, ErrorStream, LibraryPipewire, StateOutput, StreamOutput,
    TimeOutput,
};
use infrastructure_audio::{DirectOutput, DirectOutputError, needs_direct_output};

use super::receiver::ReceiverAudio;

/// About one block at the rates of the voices, well below the 20 ms of the device.
const FULL_DEVICE_PAUSE: Duration = Duration::from_millis(2);
/// A device that takes nothing for so long will not sound again, so the reader starts anew.
const STALLED_DEVICE: Duration = Duration::from_secs(5);

pub(super) enum Playback {
    Graph(StreamOutput<ReceiverAudio>),
    Direct(DirectWorker),
}

impl Playback {
    // Play straight on the card when PipeWire is missing or cannot serve this reader.
    pub(super) fn open(
        config: ConfigurationOutput,
        receiver: ReceiverAudio,
        frequency: u32,
    ) -> Result<Self, Box<dyn Error>> {
        let receiver = match LibraryPipewire::load_data() {
            Ok(library) => match StreamOutput::new_recoverable(&library, config, receiver) {
                Ok(stream) => return Ok(Self::Graph(stream)),
                Err(failure) if needs_direct_output(&failure.error) => {
                    failure.processor.ok_or(failure.error)?
                }
                Err(failure) => return Err(failure.error.into()),
            },
            Err(ErrorLoad::LibraryCollection(_) | ErrorLoad::Symbol(_)) => receiver,
            Err(error) => return Err(error.into()),
        };
        let rate = NonZeroU32::new(frequency).ok_or(ErrorStream::Configuration)?;
        Ok(Self::Direct(DirectWorker::start(receiver, rate)?))
    }

    // Preserve the graph state machine and surface playback thread failures.
    pub(super) fn status(&mut self) -> Result<StateOutput, Box<dyn Error>> {
        match self {
            Self::Graph(stream) => {
                let state = stream.current_status();
                if matches!(state, StateOutput::Error) {
                    return Err(stream
                        .cause_failure()
                        .map_or(ErrorStream::NoAvailable, ErrorStream::FailureOutput)
                        .into());
                }
                Ok(state)
            }
            Self::Direct(worker) => worker.status(),
        }
    }

    // A direct PCM never changes its output.
    pub(super) fn starts(&self) -> u32 {
        match self {
            Self::Graph(stream) => stream.starts(),
            Self::Direct(_) => 0,
        }
    }

    // Let the output rest or start it again. A direct PCM stays awake.
    pub(super) fn set_active(&mut self, active: bool) -> Result<(), ErrorStream> {
        match self {
            Self::Graph(stream) => stream.set_active(active),
            Self::Direct(_) => Ok(()),
        }
    }

    // A direct PCM has no PipeWire graph time.
    pub(super) fn time_elapsed(&mut self) -> Result<TimeOutput, ErrorStream> {
        match self {
            Self::Graph(stream) => stream.time_elapsed(),
            Self::Direct(_) => Err(ErrorStream::NoAvailable),
        }
    }

    // Wait for the owner to stop before dropping the session.
    pub(super) fn shut(&mut self) -> Result<(), Box<dyn Error>> {
        match self {
            Self::Graph(stream) => Ok(stream.shut()?),
            Self::Direct(worker) => worker.stop(),
        }
    }
}

// Join the worker even when the enclosing reader exits early.
pub(super) struct DirectWorker {
    stop: Arc<AtomicBool>,
    ready: Arc<AtomicBool>,
    handle: Option<JoinHandle<Result<(), DirectOutputError>>>,
}

impl DirectWorker {
    // Construct and release the thread-local PCM entirely on the worker.
    fn start(receiver: ReceiverAudio, rate: NonZeroU32) -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let ready = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let started = Arc::clone(&ready);
        let owner = thread::current();
        let handle = thread::Builder::new()
            .name("blindtext-alsa".into())
            .spawn(move || {
                let result = play(receiver, rate, &stopping, &started, &owner);
                owner.unpark();
                result
            })?;
        Ok(Self {
            stop,
            ready,
            handle: Some(handle),
        })
    }

    // Do not report a connected device before the first successful transfer.
    fn status(&mut self) -> Result<StateOutput, Box<dyn Error>> {
        if self.handle.as_ref().is_none_or(JoinHandle::is_finished) {
            self.stop()?;
            return Err(ErrorStream::NoAvailable.into());
        }
        if self.ready.load(Ordering::Acquire) {
            Ok(StateOutput::Playing)
        } else {
            Ok(StateOutput::Connecting)
        }
    }

    // Join once, including when setup fails before the reader loop starts.
    fn stop(&mut self) -> Result<(), Box<dyn Error>> {
        if let Some(handle) = self.handle.take() {
            self.stop.store(true, Ordering::Release);
            handle.thread().unpark();
            handle.join().map_err(|_| ErrorStream::NoAvailable)??;
        }
        Ok(())
    }
}

impl Drop for DirectWorker {
    // Cover early returns from reader assembly.
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

// Keep the device full, and sleep about one block once it takes no more.
fn play(
    receiver: ReceiverAudio,
    rate: NonZeroU32,
    stop: &AtomicBool,
    ready: &AtomicBool,
    owner: &thread::Thread,
) -> Result<(), DirectOutputError> {
    let mut output = DirectOutput::open(c"plughw", rate, receiver)?;
    let mut progress = Instant::now();
    while !stop.load(Ordering::Acquire) {
        if output.process()? == 0 {
            if progress.elapsed() > STALLED_DEVICE {
                return Err(DirectOutputError::Stalled);
            }
            thread::park_timeout(FULL_DEVICE_PAUSE);
            continue;
        }
        progress = Instant::now();
        if !ready.swap(true, Ordering::AcqRel) {
            owner.unpark();
        }
    }
    Ok(())
}
