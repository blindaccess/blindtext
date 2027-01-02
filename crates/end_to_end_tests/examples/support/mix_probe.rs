//! A mixer of two sources whose channels change inside the callback.

use crate::callback_measurement::MeasurementCallback;
use crate::native_output::{
    Closed, Life, Outcome, Source, Trace, close_output, failure, open_output, open_source, require,
    tell_reservations,
};
use ffi_pipewire::{ConfigurationOutput, LibraryPipewire, ProcessAudio, StreamOutput};
use infrastructure_audio::{ChannelMix, ErrorProcessorMix, ProcessorMix};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::thread::{self, ThreadId};

/// How a probe mixes. The channels are the ones of the voice and of the sounds, in that order.
pub struct Setup {
    pub channels: u8,
    /// Blocks of 256 samples that each source keeps.
    pub blocks: usize,
    /// Samples of each source, written before the first callback.
    pub samples: usize,
    pub trace_frames: usize,
    pub first: [(f32, f32); 2],
    pub changed: [(f32, f32); 2],
    /// Counts what is copied from the beginning, and not only since the change.
    pub counts_all: bool,
    /// Frames that are mixed before the change and after it. Once they are there nothing else is taken, so
    /// that whoever asks for the change may be late.
    pub phase_frames: Option<usize>,
}

pub struct Shared {
    /// The stream is linked. Until then nothing is taken nor traced.
    pub enabled: AtomicBool,
    pub request_change: AtomicBool,
    pub applied: AtomicBool,
    frame_of_change: AtomicUsize,
    voice_copied: AtomicU64,
    sounds_copied: AtomicU64,
    samples: AtomicU64,
    error: AtomicBool,
    trace: Trace,
    channels: usize,
    /// What the change and the first mix after it reserve, whatever the callbacks before them did.
    reservations_of_change: AtomicUsize,
    is_change_measured: AtomicBool,
    pub life: Life,
}

impl Shared {
    fn new(setup: &Setup) -> Self {
        let channels = usize::from(setup.channels);
        Self {
            enabled: AtomicBool::new(false),
            request_change: AtomicBool::new(false),
            applied: AtomicBool::new(false),
            frame_of_change: AtomicUsize::new(usize::MAX),
            voice_copied: AtomicU64::new(0),
            sounds_copied: AtomicU64::new(0),
            samples: AtomicU64::new(0),
            error: AtomicBool::new(false),
            trace: Trace::new(setup.trace_frames * channels),
            channels,
            reservations_of_change: AtomicUsize::new(0),
            is_change_measured: AtomicBool::new(false),
            life: Life::default(),
        }
    }

    pub fn has_failed(&self) -> bool {
        self.error.load(Ordering::Acquire)
    }

    pub fn frames(&self) -> usize {
        self.trace.len() / self.channels
    }

    pub fn frames_since_change(&self) -> usize {
        let change = self.frame_of_change.load(Ordering::Acquire);
        self.frames().saturating_sub(change)
    }

    /// Whether the phase in progress already has so many frames.
    fn has_phase(&self, frames: usize) -> bool {
        if self.applied.load(Ordering::Acquire) {
            self.frames_since_change() >= frames
        } else {
            self.frames() >= frames
        }
    }

    /// Whether the change was measured, and only a cycle that reserves on purpose did it there.
    pub fn is_change_right(&self, positive: bool) -> bool {
        let reserved = self.reservations_of_change.load(Ordering::Acquire) > 0;
        self.is_change_measured.load(Ordering::Acquire) && reserved == positive
    }

    /// What was copied of the voice and of the sounds.
    pub fn copied(&self) -> [u64; 2] {
        [&self.voice_copied, &self.sounds_copied].map(|copied| copied.load(Ordering::Acquire))
    }
}

pub struct ReceiverMix {
    processor: ProcessorMix<256>,
    changed: [ChannelMix; 2],
    channels: u8,
    counts_all: bool,
    phase_frames: Option<usize>,
    shared: Arc<Shared>,
    control: ThreadId,
    positive: bool,
    measurement: MeasurementCallback,
}

impl ReceiverMix {
    /// Changes the channels once it has been asked.
    fn change_channels(&mut self) -> Result<(), ()> {
        let shared = &self.shared;
        let asked = shared.request_change.load(Ordering::Acquire);
        if !asked || shared.applied.load(Ordering::Relaxed) {
            return Ok(());
        }
        let [voice, sounds] = self.changed;
        self.processor
            .establish_channels(voice, sounds)
            .map_err(|_| ())?;
        let frame = shared.frames();
        shared.frame_of_change.store(frame, Ordering::Relaxed);
        shared.applied.store(true, Ordering::Release);
        Ok(())
    }

    /// Mixes one block. The one that changes the channels is measured apart, because the interval of the
    /// first callbacks may be over by then.
    fn mix(&mut self, block: &mut [f32]) -> Result<(), ()> {
        let is_change = self.shared.request_change.load(Ordering::Acquire)
            && !self.shared.applied.load(Ordering::Relaxed);
        if !is_change {
            return self.mix_block(block);
        }
        let (mixed, reservations) = ffi_linux::count_reservations(|| {
            if self.positive {
                std::hint::black_box(vec![0_u8; 4096]);
            }
            self.mix_block(block)
        });
        let shared = &self.shared;
        shared
            .reservations_of_change
            .store(reservations, Ordering::Relaxed);
        shared.is_change_measured.store(true, Ordering::Release);
        mixed
    }

    /// Mixes one block, whose samples have to be valid and fit in the trace.
    fn mix_block(&mut self, block: &mut [f32]) -> Result<(), ()> {
        self.change_channels()?;
        if self
            .phase_frames
            .is_some_and(|most| self.shared.has_phase(most))
        {
            block.fill(0.0);
            return Ok(());
        }
        let summary = self.processor.execute_processing(block).map_err(|_| ())?;
        let shared = &self.shared;
        if self.counts_all || shared.applied.load(Ordering::Acquire) {
            let [voice, sounds] = [summary.voice, summary.sounds].map(|one| one.copied_items);
            shared
                .voice_copied
                .fetch_add(voice as u64, Ordering::Relaxed);
            shared
                .sounds_copied
                .fetch_add(sounds as u64, Ordering::Relaxed);
        }
        let is_whole = block.len().is_multiple_of(shared.channels);
        let is_valid = block
            .iter()
            .all(|sample| sample.is_finite() && sample.abs() <= 1.0);
        if is_whole && is_valid && shared.trace.write(block) {
            Ok(())
        } else {
            Err(())
        }
    }
}

impl ProcessAudio for ReceiverMix {
    fn channels(&self) -> u8 {
        self.channels
    }

    fn execute_processing(&mut self, output_result: &mut [f32]) {
        let mut _guard_measurement = self.measurement.guard_unwind();
        if !self.shared.enabled.load(Ordering::Acquire) {
            output_result.fill(0.0);
            return;
        }
        _guard_measurement = self
            .measurement
            .before_of_process(&self.shared.life.measurement, self.positive);
        if self.mix(output_result).is_err() {
            self.shared.error.store(true, Ordering::Relaxed);
            output_result.fill(0.0);
        }
        let samples = output_result.len() as u64;
        self.shared.samples.fetch_add(samples, Ordering::Relaxed);
        self.shared.life.note_callback();
    }
}

impl Drop for ReceiverMix {
    fn drop(&mut self) {
        self.shared.life.note_drop(self.control);
    }
}

/// A mixer that is already playing, with its two sources full.
pub struct Running {
    pub stream: StreamOutput<ReceiverMix>,
    pub shared: Arc<Shared>,
    sources: [Source<256>; 2],
}

/// What a closed mixer did.
pub struct Finished {
    pub trace: Vec<f32>,
    pub frames_before: usize,
    pub frames_after: usize,
    pub copied: [u64; 2],
    reservations: usize,
    samples: u64,
    closed: Closed,
}

fn channels_of(pairs: [(f32, f32); 2]) -> Result<[ChannelMix; 2], ErrorProcessorMix> {
    let [voice, sounds] = pairs.map(|(gain, pan)| ChannelMix::new(gain, pan));
    Ok([voice?, sounds?])
}

impl ReceiverMix {
    /// Fills a quiet voice and louder sounds, and gives who mixes them, what it shares and its sources.
    pub fn with_sources(
        cycle: u8,
        setup: &Setup,
    ) -> Outcome<(Self, Arc<Shared>, [Source<256>; 2])> {
        let shared = Arc::new(Shared::new(setup));
        let fill =
            |amplitude: f32| open_source::<256>(setup.blocks, &vec![amplitude; setup.samples]);
        let (source_voice, voice) = fill(0.0625)?;
        let (source_sounds, sounds) = fill(0.125)?;
        let [of_voice, of_sounds] = channels_of(setup.first)?;
        let mixer = match setup.channels {
            1 => ProcessorMix::new,
            _ => ProcessorMix::new_stereo,
        };
        let receiver = Self {
            processor: mixer(voice, sounds, 4096, of_voice, of_sounds)?,
            changed: channels_of(setup.changed)?,
            channels: setup.channels,
            counts_all: setup.counts_all,
            phase_frames: setup.phase_frames,
            shared: Arc::clone(&shared),
            control: thread::current().id(),
            positive: cycle == 1,
            measurement: MeasurementCallback::default(),
        };
        Ok((receiver, shared, [source_voice, source_sounds]))
    }
}

impl Running {
    /// Opens the stream that mixes both sources.
    pub fn open(library: LibraryPipewire, cycle: u8, setup: &Setup) -> Outcome<Self> {
        let configure = match setup.channels {
            1 => ConfigurationOutput::new,
            _ => ConfigurationOutput::stereo,
        };
        let config = configure(48_000, 128 * u32::from(cycle), 4096)?;
        let (receiver, shared, sources) = ReceiverMix::with_sources(cycle, setup)?;
        Ok(Self {
            stream: open_output(library, config, receiver, cycle)?,
            shared,
            sources,
        })
    }

    /// Closes the stream, and then its sources.
    pub fn close(self, cycle: u8) -> Outcome<Finished> {
        let Self {
            stream,
            shared,
            sources,
        } = self;
        let closed = close_output(stream, &shared.life)?;
        drop(sources);
        require(!shared.has_failed(), "audio.error_callback_mezcla")?;
        require(
            shared.is_change_right(cycle == 1),
            "audio.reservas_del_cambio",
        )?;
        let frames_before = shared.frame_of_change.load(Ordering::Acquire);
        let frames_after = shared
            .frames()
            .checked_sub(frames_before)
            .ok_or_else(|| failure("audio.indice_cambio_invalido"))?;
        Ok(Finished {
            trace: shared.trace.samples(),
            frames_before,
            frames_after,
            copied: shared.copied(),
            reservations: shared.life.reservations(cycle == 1)?,
            samples: shared.samples.load(Ordering::Acquire),
            closed,
        })
    }
}

impl Finished {
    pub fn tell(&self, cycle: u8) -> Result<(), std::io::Error> {
        tell_reservations(cycle, self.reservations);
        self.closed.tell(cycle, self.samples)
    }
}
