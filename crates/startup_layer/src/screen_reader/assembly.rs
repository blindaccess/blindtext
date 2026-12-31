//! the reader's assembly: signals, voice, audio and bus, in the order each piece requires.
//!
//! the order is the one that already works in
//! `pruebas_extremo_a_extremo/examples/soporte/primer_pcm.rs`: signals are blocked before creating
//! threads (threads inherit the mask), espeak claims its global cycle before any other thread
//! (`LC_CTYPE`), then the audio stream comes, and at the end the accessibility bus, which starts
//! its own thread.
//!
//! the assembly runs on the thread that later runs the loop: that thread is the only waiting point
//! (`park_timeout`) and is registered here as the one that the voice (when publishing pcm) and the
//! audio (when freeing space in the ring) wake. the bus wakes it on its own, because its event
//! channel is born on this same thread.
//!
//! with affinity (f11.029, by default), this thread is pinned to the kernel CPU before creating the
//! input and the bus, which inherit it (and the voice, with `con-voz`); pipewire creates its audio
//! thread with the original mask.

use std::error::Error;
use std::sync::Arc;
use std::thread;
use std::time::Instant;

use application_layer::marks::{Causes, Key, MarkFrame, NoticeCutoff, RecordInRing};

use concurrency::Producer;
use domain::{ReaderKey, SourceEnergy};
use ffi_pipewire::ConfigurationOutput;
use infrastructure_audio::{
    BenchmarkSounds, ControlAudio, ErrorSounds, ProducerAudio, create_stream_audio,
};
use infrastructure_speech::EngineReader;
use infrastructure_voice_output::{AudioRun, ClipOfKey, EachCall, Playback};
use messages::speak_focus::{FREQUENCY_INVALIDATES, WITHOUT_MARK_AUDIO};

mod accelerator;
mod engines;

pub(in crate::screen_reader) use accelerator::take_device_left;

use super::affinity::{Scheduling, SchedulingApplied};
use super::configuration::ReaderConfig;
use super::keyboard::{
    ClientOfInput, DataKeyboard, FirstOpening, Keyboard, PiecesCutoff, ThreadOfInput,
};
use infrastructure_voice_output::CountersAudio;
use messages::language::SessionLanguage;
use messages::screen_reader::{MissingVoice, ReaderAnnouncement};

use super::startup_trace::StartupTrace;
use crate::diagnostics::bus::{Live, open_live};
use engines::mount_engine;
use infrastructure_voice_output::{BLOCK_AUDIO, SpeechOutput};
use infrastructure_voice_output::{CutoffFrame, MAXIMUM_FRAMES, ReceiverAudio};

/// blocks that fit in the audio ring.
const BLOCKS_IN_RING: usize = 128;
/// `node.latency` frames that the stream asks of pipewire by default, counted at the graph's
/// frequency (`FREQUENCY_OF_GRAPH`). it is the lowest figure that produced no cut in the
/// measurements of decision 0057; this single place's value applies to the reader and to
/// `diagnostico hablar-foco`.
const LATENCY_FRAMES: u32 = 256;
/// samples of the fade on cut, the same one `speech_output` uses.
const SAMPLES_FADE: usize = 96;
/// frames of one pipewire graph cycle with its default quantum (1024 at 48 kHz).
const FRAMES_PER_CYCLE: u64 = 1024;
/// frequency at which pipewire counts the frames of a graph cycle.
const FREQUENCY_OF_GRAPH: u64 = 48_000;
/// the same graph frequency, as `node.latency` requests it.
const FREQUENCY_OF_GRAPH_U32: u32 = 48_000;
/// graph audio cycles the current voice may have written ahead of the callback.
const CYCLES_OF_LEAD: u64 = 2;

/// the assembly's own failures; each piece's failures go up with its own.
#[derive(Debug, thiserror::Error)]
pub enum ErrorSpeakFocus {
    #[error("{}", FREQUENCY_INVALIDATES)]
    FrequencyInvalidates,
    #[error("{}", WITHOUT_MARK_AUDIO)]
    WithoutMarkAudio,
}

/// what the control assembles for the key cut marks.
pub struct TimingWriters {
    pub notice: Arc<NoticeCutoff>,
    /// marks from the input thread: arrival and generation raised.
    pub writer_input: RecordInRing,
    /// callback marks: first frame after the cut.
    pub writer_frame: RecordInRing,
    /// zero time of all the run's marks.
    pub base: Instant,
    /// the cause generator, shared with the loop.
    pub causes: Arc<Causes>,
    /// where the input thread records the keys that cut.
    pub keycaps: Producer<Key>,
}

impl TimingWriters {
    // Split startup instrumentation between the keyboard and audio callback.
    fn into_inputs(self, key_button: ReaderKey) -> (DataKeyboard, PiecesCutoff, CutoffFrame) {
        let data_keyboard = DataKeyboard {
            notice: Arc::clone(&self.notice),
            base: self.base,
            causes: Arc::clone(&self.causes),
            key_button,
        };
        let pieces = PiecesCutoff {
            notice: Arc::clone(&self.notice),
            output_writer: self.writer_input,
            base: self.base,
            causes: self.causes,
            keycaps: self.keycaps,
        };
        let cutoff_frame = CutoffFrame {
            notice: self.notice,
            output_writer: self.writer_frame,
            base: self.base,
            changed_ns: None,
        };
        (data_keyboard, pieces, cutoff_frame)
    }
}

/// the cut, the producer, the audio stream and what was requested from pipewire.
struct PartAudio {
    control: ControlAudio,
    producer: ProducerAudio<BLOCK_AUDIO>,
    audio_stream: Playback,
    counters: Arc<CountersAudio>,
    requested_entry: (u32, u32),
}

/// how the keyboard was opened at the start.
#[derive(Default)]
pub struct MountedInput {
    /// the input thread and its client, if the keyboard monitor could be opened.
    pub(super) opened: Option<(ThreadOfInput, ClientOfInput)>,
    /// opening the input was attempted and failed: the command continues without a key cut.
    pub(super) has_failed: bool,
    /// another reader, such as Orca, has the keyboard monitor: it yields without a fight (f08.002).
    pub(super) foreign: Option<ReaderAnnouncement>,
}

impl MountedInput {
    // The keys stay with another reader, and this one says so.
    fn left_to(notice: ReaderAnnouncement) -> Self {
        Self {
            foreign: Some(notice),
            ..Self::default()
        }
    }

    fn of_opening(opening: FirstOpening) -> Self {
        match opening {
            FirstOpening::Opened(thread, client) => Self {
                opened: Some((thread, client)),
                ..Self::default()
            },
            FirstOpening::Taken => Self::left_to(ReaderAnnouncement::KeyboardTaken),
            // without a session bus nobody gives the keys, and the user has to know it
            FirstOpening::WithoutSession | FirstOpening::Failed => Self {
                has_failed: true,
                ..Self::default()
            },
        }
    }
}

/// everything the loop uses, already assembled.
pub struct ReaderAssembly {
    pub voice: SpeechOutput,
    pub live: Live,
    /// the stream that plays, with its control and what it counts.
    pub audio: AudioRun,
    /// how the keyboard monitor was opened.
    pub input_entry: MountedInput,
    /// requested voice that could not be assembled and that prompted the eSpeak fallback.
    pub notice_speech: Option<MissingVoice>,
    /// what is needed to reopen the monitor when Orca releases the name.
    pub keyboard: Keyboard,
    /// the CPU and the share that were left for the kernel, the bus and the input.
    pub scheduling: SchedulingApplied,
}

/// What the reader is assembled for.
#[derive(Clone, Copy)]
pub(super) struct AssemblyRequest<'a> {
    pub config: &'a ReaderConfig,
    pub language: SessionLanguage,
    /// Orca already speaks, so it keeps the keys. They are asked for when it leaves.
    pub leaves_keyboard: bool,
}

/// Sets up the voice, the audio stream and the mirror service, in that order. `frame_state` is the mark
/// that the audio callback writes when it delivers the first frame of each phrase.
///
/// does not discover the bus applications: that is done by whoever runs the reader after greeting
/// (f11.005), so that the greeting does not wait for the mirror to fill.
///
/// # Errors
/// Fails when the voice, `PipeWire` or the accessibility bus assembly fails.
pub(super) fn mount(
    frame_state: MarkFrame,
    request: AssemblyRequest<'_>,
    marks: TimingWriters,
    trace: Option<&mut StartupTrace>,
) -> Result<ReaderAssembly, Box<dyn Error>> {
    let AssemblyRequest {
        config, language, ..
    } = request;
    let mut startup = MountStartup {
        scheduling: Scheduling::prepare(config)?,
        trace,
    };
    let (data_keyboard, pieces, cutoff_frame) = marks.into_inputs(config.key_reader);
    let (engine, audio, notice_speech) =
        mount_speech_and_audio(frame_state, config, language, cutoff_frame, &mut startup)?;
    let speech_control = engine.control();
    // optional key cut; `Keyboard` keeps what is needed to reopen the monitor (f08.002)
    let mut keyboard = Keyboard::new(&audio.control, speech_control, data_keyboard);
    let input_entry = if request.leaves_keyboard {
        MountedInput::left_to(ReaderAnnouncement::KeyboardOccupied)
    } else {
        MountedInput::of_opening(keyboard.open_first(pieces))
    };
    let live = open_live()?;
    if let Some(trace) = startup.trace {
        trace.bus_connected();
    }
    Ok(ReaderAssembly {
        voice: mount_voice(engine, &audio.control, audio.producer, language)?,
        live,
        audio: AudioRun::new(
            audio.audio_stream,
            audio.control,
            audio.counters,
            audio.requested_entry,
            power_source,
        ),
        input_entry,
        notice_speech,
        keyboard,
        scheduling: startup.scheduling.applied_item(),
    })
}

// What feeds the computer. Some laptops take long to answer.
fn power_source() -> SourceEnergy {
    infrastructure_system::read_source_energy().unwrap_or(SourceEnergy::Unrecognized)
}

// The recordings of the keys, which are only in Spanish.
const fn clip_of_key(language: SessionLanguage) -> ClipOfKey {
    match language {
        SessionLanguage::Spanish => messages::key_clip_character,
        SessionLanguage::English => |_| None,
    }
}

/// sets up the voice output with the tones generated at the engine's frequency.
fn mount_voice(
    engine: EngineReader,
    control: &ControlAudio,
    producer: ProducerAudio<BLOCK_AUDIO>,
    language: SessionLanguage,
) -> Result<SpeechOutput, ErrorSounds> {
    let sounds = BenchmarkSounds::new(engine.frequency())?;
    Ok(SpeechOutput::new(
        engine,
        control.clone(),
        producer,
        sounds,
        clip_of_key(language),
    ))
}

// Carry startup-only scheduling and measurements while mounting the devices.
struct MountStartup<'a> {
    scheduling: Scheduling,
    trace: Option<&'a mut StartupTrace>,
}

/// the voice and the audio, with the core's affinity and share applied at their moment: the voice
/// inherits the CPU only with `con-voz`, pipewire's thread is born with the original mask and, at
/// the end, the loop thread is pinned and given its share so that the input and the bus inherit
/// them.
fn mount_speech_and_audio(
    frame_state: MarkFrame,
    config: &ReaderConfig,
    language: SessionLanguage,
    cutoff_frame: CutoffFrame,
    startup: &mut MountStartup<'_>,
) -> Result<(EngineReader, PartAudio, Option<MissingVoice>), Box<dyn Error>> {
    startup.scheduling.before_of_the_speech()?;
    let (engine, notice_speech) = mount_engine(config, language)?;
    engine.register_consumer(thread::current())?;
    let audio_probe = startup.trace.as_mut().map(|trace| {
        trace.voice_ready();
        trace.audio_probe()
    });
    startup.scheduling.before_of_audio()?;
    let audio = mount_audio(
        engine.frequency(),
        frame_state,
        config,
        cutoff_frame,
        audio_probe,
    )?;
    startup.scheduling.after_of_audio()?;
    Ok((engine, audio, notice_speech))
}

/// how much current audio the voice may have written ahead of the callback, in voice samples: what
/// was requested, or by default [`CYCLES_OF_LEAD`] graph cycles. `None` does not limit.
fn lead_in_samples(request: Option<usize>, frequency: u32) -> Option<usize> {
    match request {
        Some(0) => None,
        Some(samples) => Some(samples),
        None => {
            let pictures = CYCLES_OF_LEAD * FRAMES_PER_CYCLE * u64::from(frequency);
            let samples = pictures.div_ceil(FREQUENCY_OF_GRAPH);
            Some(usize::try_from(samples).unwrap_or(usize::MAX))
        }
    }
}

/// the stream configuration: the latency requested (`node.latency`) comes from the options.
fn configure_output(
    frequency: u32,
    config: &ReaderConfig,
) -> Result<ConfigurationOutput, Box<dyn Error>> {
    let (pictures, base) = latency_requested(config.latency, config.latency_base);
    // interleaved stereo: with a single channel, WirePlumber hooks the stream only to the left
    // channel of the sink and the user hears the voice in one earpiece (f09.001)
    let configuration = ConfigurationOutput::stereo(frequency, pictures, MAXIMUM_FRAMES)?;
    match base {
        Some(base) => Ok(configuration.with_latency_in(base)?),
        None => Ok(configuration),
    }
}

/// `node.latency` requested, as frames and base. without its own request they are
/// `LATENCY_FRAMES` at the graph frequency, so the value does not change with the voice's
/// frequency; with a requested frame count and no base it is counted at the stream's frequency, as
/// always.
fn latency_requested(latency: Option<u32>, base: Option<u32>) -> (u32, Option<u32>) {
    match (latency, base) {
        (None, None) => (LATENCY_FRAMES, Some(FREQUENCY_OF_GRAPH_U32)),
        (None, base) => (LATENCY_FRAMES, base),
        (Some(pictures), base) => (pictures, base),
    }
}

/// the audio ring with its cut and the pipewire stream that consumes it.
fn mount_audio(
    frequency: u32,
    frame_state: MarkFrame,
    config: &ReaderConfig,
    cutoff: CutoffFrame,
    audio_probe: Option<EachCall>,
) -> Result<PartAudio, Box<dyn Error>> {
    let (control, producer, processor) = create_stream_audio::<BLOCK_AUDIO>(BLOCKS_IN_RING)?;
    let mut producer = match lead_in_samples(config.lead, frequency) {
        Some(samples) => producer.with_lead_maximum(samples)?,
        None => producer,
    };
    let mark = control
        .current_item()
        .ok_or(ErrorSpeakFocus::WithoutMarkAudio)?;
    producer.prepare_generation(&mark)?;
    let processor = processor
        .with_fade_cutoff(SAMPLES_FADE)?
        .with_wake(thread::current())
        .with_frequency(frequency);
    let configuration = configure_output(frequency, config)?;
    let requested_entry = configuration.latency_requested();
    let frame_state = frame_state.with_frequency(frequency);
    let (receiver, counters) = ReceiverAudio::new(processor, frame_state, Some(cutoff));
    let receiver = receiver.with_each_call(audio_probe);
    let audio_stream = Playback::open(configuration, receiver, frequency)?;
    Ok(PartAudio {
        control,
        producer,
        audio_stream,
        counters,
        requested_entry,
    })
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn default_lead_is_two_voice_cycles() {
        assert_eq!(lead_in_samples(None, 48_000), Some(2048));
        assert_eq!(lead_in_samples(None, 22_050), Some(941));
    }

    #[test]
    fn without_request_latency_uses_graph_frequency_and_default_lead() {
        assert_eq!(latency_requested(None, None), (256, Some(48_000)));
        assert_eq!(latency_requested(None, Some(22_050)), (256, Some(22_050)));
    }

    #[test]
    fn requested_latency_without_base_uses_stream_frequency() {
        assert_eq!(latency_requested(Some(64), None), (64, None));
        assert_eq!(
            latency_requested(Some(64), Some(48_000)),
            (64, Some(48_000))
        );
    }

    #[test]
    fn requested_lead_takes_precedence_and_zero_means_unlimited() {
        assert_eq!(lead_in_samples(Some(300), 22_050), Some(300));
        assert_eq!(lead_in_samples(Some(0), 22_050), None);
    }
}
