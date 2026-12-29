//! Choose one playback owner at startup and join it before shutdown.

use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use application_layer::voice_port::VoiceBroken;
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

pub enum Playback {
    Graph(StreamOutput<ReceiverAudio>),
    Direct(DirectWorker),
}

impl Playback {
    /// Play straight on the card when `PipeWire` is missing or cannot serve this reader.
    ///
    /// # Errors
    /// Neither the graph nor the card can play.
    pub fn open(
        config: ConfigurationOutput,
        receiver: ReceiverAudio,
        frequency: u32,
    ) -> Result<Self, VoiceBroken> {
        let receiver = match LibraryPipewire::load_data() {
            Ok(library) => match StreamOutput::new_recoverable(&library, config, receiver) {
                Ok(stream) => return Ok(Self::Graph(stream)),
                Err(failure) if needs_direct_output(&failure.error) => failure
                    .processor
                    .ok_or(failure.error)
                    .map_err(VoiceBroken::new)?,
                Err(failure) => return Err(VoiceBroken::new(failure.error)),
            },
            Err(ErrorLoad::LibraryCollection(_) | ErrorLoad::Symbol(_)) => receiver,
            Err(error) => return Err(VoiceBroken::new(error)),
        };
        let rate = NonZeroU32::new(frequency)
            .ok_or(ErrorStream::Configuration)
            .map_err(VoiceBroken::new)?;
        let worker = DirectWorker::start(receiver, rate).map_err(VoiceBroken::new)?;
        Ok(Self::Direct(worker))
    }

    // Preserve the graph state machine and surface playback thread failures.
    pub(super) fn status(&mut self) -> Result<StateOutput, VoiceBroken> {
        match self {
            Self::Graph(stream) => {
                let state = stream.current_status();
                if matches!(state, StateOutput::Error) {
                    let cause = stream.cause_failure();
                    return Err(VoiceBroken::new(
                        cause.map_or(ErrorStream::NoAvailable, ErrorStream::FailureOutput),
                    ));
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

    /// A direct PCM has no `PipeWire` graph time.
    ///
    /// # Errors
    /// The graph does not tell its time.
    pub fn time_elapsed(&mut self) -> Result<TimeOutput, ErrorStream> {
        match self {
            Self::Graph(stream) => stream.time_elapsed(),
            Self::Direct(_) => Err(ErrorStream::NoAvailable),
        }
    }

    /// Wait for the owner to stop before dropping the session.
    ///
    /// # Errors
    /// The stream or the thread of the card did not end well.
    pub fn shut(&mut self) -> Result<(), VoiceBroken> {
        match self {
            Self::Graph(stream) => stream.shut().map_err(VoiceBroken::new),
            Self::Direct(worker) => worker.stop(),
        }
    }
}

// Join the worker even when the enclosing reader exits early.
pub struct DirectWorker {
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
    fn status(&mut self) -> Result<StateOutput, VoiceBroken> {
        if self.handle.as_ref().is_none_or(JoinHandle::is_finished) {
            self.stop()?;
            return Err(VoiceBroken::new(ErrorStream::NoAvailable));
        }
        if self.ready.load(Ordering::Acquire) {
            Ok(StateOutput::Playing)
        } else {
            Ok(StateOutput::Connecting)
        }
    }

    // Join once, including when setup fails before the reader loop starts.
    fn stop(&mut self) -> Result<(), VoiceBroken> {
        if let Some(handle) = self.handle.take() {
            self.stop.store(true, Ordering::Release);
            handle.thread().unpark();
            let ended = handle.join();
            let ended = ended.map_err(|_| VoiceBroken::new(ErrorStream::NoAvailable))?;
            ended.map_err(VoiceBroken::new)?;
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
