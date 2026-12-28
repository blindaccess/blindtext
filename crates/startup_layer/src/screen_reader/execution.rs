//! The reader's run: mount, run the loop and close, in order.
//!
//! It is the same run for the real reader and for `blindtext diagnostico hablar-foco`; the
//! diagnostic only adds a [`Gancho`] that prints what the reader keeps silent. Latency marks are
//! always on and wait in their rings until someone reads them when closing.
//!
//! A cold start greets before discovery. A failure restart discovers applications first so it can
//! speak the current focus. The bus queues events during discovery.

use std::error::Error;
use std::sync::Arc;
use std::time::{Duration, Instant};

use concurrency::{Consumer, PolicyWait, ReaderMarks, create_marks, create_ring};
use infrastructure_atspi::access_path::TIMEOUT_DEREGISTRATION;

use super::Outcome;
use super::audio_run::AudioRun;
use super::configuration::ReaderConfig;
use super::frame_state::{MarkFrame, NoticeFrame};
use super::input_entry::{self, NoticeCutoff};
use messages::language::SessionLanguage;
use messages::screen_reader::MissingVoice;

use super::assembly::{AssemblyRequest, ReaderAssembly, TimingWriters, mount};
use super::event_loop::{ReaderLoop, ShutdownEvent};
use super::hook_callback::{Hook, ShutdownAudio, ShutdownData, StartupGreeting};
use super::origin_state::{Causes, Key};
use super::policy::wait_policy;
use super::reader_start::{ReaderLaunch, start_coexistence, with_coexistence};
use super::registration::RecordInRing;
use super::session::{ReaderSession, SessionEnd};
use super::stages::Marker;
use super::thread_priority::ThreadPriority;

/// Marks that fit in the ring: four per focus change, about four thousand changes.
const SLOTS_MARKS: usize = 16_384;
/// Marks that fit in the audio callback's ring: two per focus change.
const SLOTS_FRAMES: usize = 4_096;
/// Marks that fit in the input thread's ring: two per key that cuts.
const SLOTS_INPUT: usize = 4_096;
/// Marks that fit in the callback's ring after a cut: one per cut.
const SLOTS_CUTOFF_FRAME: usize = 1_024;
/// Keys that the input thread may have recorded without the loop having drained them.
const SLOTS_KEYS: usize = 256;

/// What is created before mounting: the zero hour, the mark rings and the first-frame notices. The
/// callback's and the input thread's marks go in separate rings because each has its own producer;
/// the mount keeps the writers.
struct Marks {
    indicator: Marker,
    notice: Arc<NoticeFrame>,
    /// The first-audible-frame notice for the character echo.
    notice_echo: Arc<NoticeFrame>,
    /// the notice of the cursor text's first audible frame.
    notice_text: Arc<NoticeFrame>,
    rings: Rings,
    /// The cause generator and the key ring that the loop drains.
    origin_state: (Arc<Causes>, Consumer<Key>),
}

/// The run's four mark rings, with their readers together.
struct Rings {
    screen_reader: ReaderMarks,
    reader_frames: ReaderMarks,
    reader_input: ReaderMarks,
    reader_cutoff_frame: ReaderMarks,
}

impl Rings {
    /// The readers of the four rings, so the hook can read them when closing.
    fn readers(&mut self) -> [&mut ReaderMarks; 4] {
        [
            &mut self.screen_reader,
            &mut self.reader_frames,
            &mut self.reader_input,
            &mut self.reader_cutoff_frame,
        ]
    }
}

/// Creates the run's marks. The zero of the hours is the same for the loop and for the audio
/// callback, so they can be subtracted.
fn prepare_marks() -> Result<(MarkFrame, TimingWriters, Marks), Box<dyn Error>> {
    let base = Instant::now();
    let (output_writer, screen_reader) = create_marks(SLOTS_MARKS)?;
    let (writer_frames, reader_frames) = create_marks(SLOTS_FRAMES)?;
    let (writer_input, reader_input) = create_marks(SLOTS_INPUT)?;
    let (writer_cutoff_frame, reader_cutoff_frame) = create_marks(SLOTS_CUTOFF_FRAME)?;
    let output_writer = RecordInRing::new_item(output_writer);
    let writer_frames = RecordInRing::new_item(writer_frames);
    let writer_input = RecordInRing::new_item(writer_input);
    let writer_cutoff_frame = RecordInRing::new_item(writer_cutoff_frame);
    let causes = Causes::new_items();
    let (keycaps, keys_loop) = create_ring(SLOTS_KEYS)?;
    let notice = Arc::new(NoticeFrame::default());
    let notice_echo = Arc::new(NoticeFrame::default());
    let notice_text = Arc::new(NoticeFrame::default());
    let frame_state = MarkFrame::new_instance(
        Arc::clone(&notice),
        Arc::clone(&notice_echo),
        Arc::clone(&notice_text),
        writer_frames,
        base,
    );
    let pieces = TimingWriters {
        notice: NoticeCutoff::new_item(),
        writer_input,
        writer_frame: writer_cutoff_frame,
        base,
        causes: Arc::clone(&causes),
        keycaps,
    };
    let marks = Marks {
        indicator: Marker::new_item(output_writer, base),
        notice,
        notice_echo,
        notice_text,
        rings: Rings {
            screen_reader,
            reader_frames,
            reader_input,
            reader_cutoff_frame,
        },
        origin_state: (causes, keys_loop),
    };
    Ok((frame_state, pieces, marks))
}

/// Runs the reader until a termination signal. The calling thread is the core's: it runs the loop
/// and is the one the voice and audio wake.
///
/// # Errors
/// Fails the mount (signals, voice, audio or bus), the bus discovery, the voice or audio dies
/// during the run, or what the hook writes fails.
pub fn run(config: &ReaderConfig, locale: SessionLanguage, hook: &mut dyn Hook) -> Outcome {
    let mut session = ReaderSession::new(None)?;
    run_session(config, locale, hook, &mut session, ReaderLaunch::Diagnostic).map(|_| ())
}

// Mount and tear down one run with the current preferences.
pub(super) fn run_session(
    config: &ReaderConfig,
    locale: SessionLanguage,
    hook: &mut dyn Hook,
    session: &mut ReaderSession,
    launch: ReaderLaunch,
) -> Result<SessionEnd, Box<dyn Error>> {
    let watch = start_coexistence(launch, locale)?;
    let (mut assembly, mut marks) = prepare_reader(config, locale, session, watch.orca)?;
    let startup = start_discovery(&mut assembly, hook, session)?;
    let ReaderAssembly {
        mut voice,
        live,
        audio_stream,
        control,
        counters,
        requested_entry,
        input_entry,
        input_failed,
        keyboard_foreign,
        keyboard,
        ..
    } = assembly;
    let mut audio = AudioRun::new_item(audio_stream, control, counters, requested_entry)
        .with_route_probe(launch != ReaderLaunch::Diagnostic)
        .with_awake(config.output_awake);
    let (thread_input, client_input) = separate_input(input_entry);
    voice.watch_first_sound(Arc::clone(&marks.notice));
    let event_loop = ReaderLoop::new(live, voice, marks.indicator, Arc::clone(&marks.notice))
        .with_journal(super::Log::for_launch(launch, is_captured()))
        .with_input(client_input, input_failed)
        .with_source(marks.origin_state.0, marks.origin_state.1);
    let notices = (&marks.notice_echo, &marks.notice_text);
    let event_loop = apply_preferences(event_loop, config, notices, startup.notice_speech);
    // Every reader thread exists once the mount returns.
    let priority = ThreadPriority::start(config.portion_us, locale);
    let without_keyboard = keyboard_foreign.is_some() || input_failed;
    let mut event_loop = with_coexistence(event_loop, keyboard, without_keyboard, watch, priority);
    recover_startup_focus(&mut event_loop, &startup, launch, hook)?;
    let outcome = event_loop.run_command(config.events, session, &mut audio);
    let notification = outcome.as_ref().ok().map(|end| session.finish(*end));
    let close_out = event_loop.shut();
    let shutdown_input = join_input(thread_input);
    let mut readers = marks.rings.readers();
    let closed_item = shutdown_input.and(shut(hook, close_out, audio, &mut readers));
    let end = outcome?;
    notification.transpose()?;
    closed_item?;
    Ok(end)
}

// Tell whether what is said is also written, for a check.
fn is_captured() -> bool {
    std::env::var_os("BLINDTEXT_REGISTRAR_DICHOS").is_some()
}

// Tell whether eSpeak speaks in the place of the voice that was chosen.
const fn has_lost_voice(missing: Option<MissingVoice>) -> bool {
    !matches!(missing, None | Some(MissingVoice::Navigation))
}

// Give the loop the user's preferences and their notices.
fn apply_preferences(
    event_loop: ReaderLoop,
    config: &ReaderConfig,
    (echo, text): (&Arc<NoticeFrame>, &Arc<NoticeFrame>),
    missing: Option<MissingVoice>,
) -> ReaderLoop {
    event_loop
        .with_stop_core(config.stop_core_ms)
        .with_preferences_of_text(config, Arc::clone(echo))
        .with_key_reader(config.key_reader)
        .with_notice_text(Arc::clone(text))
        .with_prewarmed(!config.without_prewarmed)
        .with_wait(policy_wait(config))
        .with_missing_voice(has_lost_voice(missing))
}

// Prefer confirmed focus after a fault and retain the greeting as a fallback.
fn recover_startup_focus(
    event_loop: &mut ReaderLoop,
    startup: &StartupGreeting,
    launch: ReaderLaunch,
    hook: &mut dyn Hook,
) -> Outcome {
    if startup.recover_first {
        if !event_loop.announce_startup_focus()? {
            startup.greet(hook, &mut event_loop.voice)?;
        }
    } else if launch != ReaderLaunch::Diagnostic {
        event_loop.recover_startup_focus();
    }
    event_loop.announce_startup_notices(launch)
}

// Assemble the reader and its timing rings before announcing startup. An Orca that was already there
// keeps the keys and the voice.
fn prepare_reader(
    config: &ReaderConfig,
    locale: SessionLanguage,
    session: &mut ReaderSession,
    orca: bool,
) -> Result<(ReaderAssembly, Marks), Box<dyn Error>> {
    let (frame_state, pieces, marks) = prepare_marks()?;
    let request = AssemblyRequest {
        config,
        language: locale,
        leaves_keyboard: orca,
    };
    let assembly = mount(frame_state, request, pieces, session.startup_trace.as_mut())?;
    Ok((assembly, marks))
}

// Discover applications, greeting first unless a failure allows focus recovery.
fn start_discovery(
    assembly: &mut ReaderAssembly,
    hook: &mut dyn Hook,
    session: &ReaderSession,
) -> Result<StartupGreeting, Box<dyn Error>> {
    let startup = StartupGreeting {
        recover_first: session.take_failure_marker()
            && assembly.keyboard_foreign.is_none()
            && assembly.notice_speech.is_none()
            && hook.allows_focus_recovery(),
        scheduling: assembly.scheduling,
        policy: wait_policy(&assembly.control),
        keyboard_foreign: assembly.keyboard_foreign,
        notice_speech: assembly.notice_speech,
    };
    if !startup.recover_first {
        startup.greet(hook, &mut assembly.voice)?;
    }
    panic_of_test();
    assembly.live.service().discover()?;
    Ok(startup)
}

/// f11.020 test: if `BLINDTEXT_PANICO_PRUEBA` names a file that exists, it is consumed and the
/// reader dies of a panic after the greeting. It serves to measure the service restart and does not
/// happen again because the file is gone.
fn panic_of_test() {
    if let Some(file_path) = std::env::var_os("BLINDTEXT_PANICO_PRUEBA")
        && std::fs::remove_file(&file_path).is_ok()
    {
        panic!("pánico de prueba para medir el reinicio");
    }
}

/// Closes in order (first the audio, then the voice, whose thread ends when it is dropped, and
/// finally the bus) and passes everything to the hook. The flow's time is queried before closing
/// it.
fn shut(
    hook_callback: &mut dyn Hook,
    close_out: ShutdownEvent,
    mut audio: AudioRun,
    readers: &mut [&mut ReaderMarks],
) -> Outcome {
    // Cancel the startup graph lookup before closing the playback owner.
    audio.cancel_route_probe();
    let time_elapsed = audio.audio_stream.time_elapsed();
    let shutdown_audio = audio.audio_stream.shut();
    let counted = audio.counters.state_snapshot();
    let cuts = audio.control.cuts_audio();
    let policy = audio.control.policy_thread();
    let mut counters = close_out.counters;
    counters.audio_copied = counted.copied_items;
    drop(close_out.voice);
    let unregistration = close_out.live.close_unregistering(TIMEOUT_DEREGISTRATION);
    let project_data = ShutdownData {
        journal: &close_out.journal,
        wakeups: &close_out.wakeups,
        counters,
        readers,
        audio: ShutdownAudio {
            counted,
            cuts,
            policy,
            requested_entry: audio.requested_entry,
            time_elapsed,
        },
        unregistration,
    };
    hook_callback.shut(project_data)?;
    shutdown_audio?;
    // Keep the session-bus name until the keyboard and audio are closed.
    drop(close_out.session_watch);
    Ok(())
}

/// The loop's wait policy according to the configuration: no spin by default.
fn policy_wait(config: &ReaderConfig) -> PolicyWait {
    PolicyWait {
        rotation: Duration::from_micros(config.rotation_us),
        pane: Duration::from_millis(config.window_rotation_ms),
    }
}

/// Separates the input thread's handle (which stays in control) from its client (which goes to the
/// loop).
fn separate_input(
    input_entry: Option<input_entry::Input>,
) -> (
    Option<input_entry::ThreadOfInput>,
    Option<input_entry::ClientOfInput>,
) {
    match input_entry {
        Some(input_entry::Input { threadlet, client }) => (Some(threadlet), Some(client)),
        None => (None, None),
    }
}

/// The input client went with the loop: the input thread ends and is joined here, off the fast path
/// and before reading the cut marks.
fn join_input(threadlet: Option<input_entry::ThreadOfInput>) -> Outcome {
    let Some(threadlet) = threadlet else {
        return Ok(());
    };
    let _ = threadlet.request_stop();
    threadlet.wait_until_ready()?;
    Ok(())
}
