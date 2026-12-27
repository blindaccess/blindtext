//! Passive worker: cuts at input and publishes frames without turning them into commands.
#![allow(clippy::result_large_err)] // Conserva errores completos sin box en el camino de entrada.

use std::any::Any;
use std::io;
use std::os::fd::{AsFd, BorrowedFd};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::sync_channel;
use std::thread;
use std::time::{Duration, Instant};

use application_layer::CutoffImmediate;
use concurrency::{Consumer, ErrorCreationRing, ErrorSending, Producer, Reading, create_ring};
use domain::{OperatingMode, PolicyCutoffKeyboard};
use ffi_linux::{Alarm, WaitEpoll};
use infrastructure_dbus::ErrorLoop;
use thiserror::Error;

mod close_out;
mod held_key;
mod navigation;

pub use close_out::{EndServiceInput, ErrorThreadInput, ThreadInput};

use crate::exit_notice::NoticeOutput;
use crate::input_cutoff::cut_per_event;
use crate::keyboard::EventKeyboard;
use crate::repetition::{ConfigurationRepetition, ErrorRepetition, Repeater};
use crate::{
    ConfigurationMonitor, ErrorMonitorKeyboard, ErrorShutdownMonitor, EventWithCutoff,
    MonitorKeyboard,
};
use navigation::{CONTROL_WAKE, NavigationGrabs, wait_for_input};

#[derive(Clone, Copy, Debug)]
pub struct ConfigurationServiceInput<'a> {
    pub direction_value: &'a str,
    pub monitor: ConfigurationMonitor,
    pub capacity_output: usize,
    pub policy_cutoff: PolicyCutoffKeyboard,
    pub limit_opening: Instant,
}

// Keeps the full error inline, same as Monitor, without boxing it on the heap.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Error)]
pub enum ErrorStartInput {
    #[error("entrada.anillo")]
    Ring(#[from] ErrorCreationRing),
    #[error("entrada.sistema")]
    Platform(#[from] io::Error),
    #[error("entrada.monitor")]
    Monitor(#[from] ErrorMonitorKeyboard),
    #[error("entrada.repeticion")]
    Repetition(#[from] ErrorRepetition),
}

impl ErrorStartInput {
    /// Whether the desktop runs a file that an update has replaced.
    #[must_use]
    pub fn desktop_updated(&self) -> bool {
        let Self::Monitor(error) = self else {
            return false;
        };
        let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(error);
        while let Some(current) = cause {
            if matches!(
                current.downcast_ref(),
                Some(crate::ErrorIdentityCompositor::Replaced)
            ) {
                return true;
            }
            cause = current.source();
        }
        false
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum ReasonEndInput {
    #[error("entrada.detenida")]
    Stop = 2,
    #[error("entrada.cola_llena")]
    QueueFull = 3,
    #[error("entrada.consumidor_desconectado")]
    ConsumerDisconnected = 4,
    #[error("entrada.monitor")]
    Monitor = 5,
    #[error("entrada.espera")]
    WaitState = 6,
    #[error("entrada.aviso")]
    Notice = 7,
    #[error("entrada.panico")]
    Panic = 8,
    #[error("entrada.repeticion")]
    Repetition = 9,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateInput {
    Starting,
    Executing,
    Complete(ReasonEndInput),
}

// The terminal failure of the input path reserves no memory to store its cause.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Error)]
pub enum DetailEndInput {
    #[error("entrada.monitor")]
    Monitor(#[source] ErrorMonitorKeyboard),
    #[error("entrada.sistema")]
    Platform(#[source] io::Error),
    #[error("entrada.repeticion")]
    Repetition(#[source] ErrorRepetition),
}

struct Shared {
    stoppage: AtomicBool,
    capture: navigation::CaptureRequests,
    current_status: AtomicU8,
    notice_stop: Alarm,
    exit_notice: NoticeOutput,
}

impl Shared {
    fn new_item() -> io::Result<Self> {
        Ok(Self {
            stoppage: AtomicBool::new(false),
            capture: navigation::CaptureRequests::default(),
            current_status: AtomicU8::new(0),
            notice_stop: Alarm::new_item().map_err(io::Error::from)?,
            exit_notice: NoticeOutput::new_item()?,
        })
    }

    fn halt(&self) -> io::Result<()> {
        self.stoppage.store(true, Ordering::Release);
        self.notice_stop.wake().map_err(io::Error::from)
    }

    fn current_status(&self) -> StateInput {
        match self.current_status.load(Ordering::Acquire) {
            0 => StateInput::Starting,
            1 => StateInput::Executing,
            source_code => StateInput::Complete(match source_code {
                2 => ReasonEndInput::Stop,
                3 => ReasonEndInput::QueueFull,
                4 => ReasonEndInput::ConsumerDisconnected,
                5 => ReasonEndInput::Monitor,
                6 => ReasonEndInput::WaitState,
                7 => ReasonEndInput::Notice,
                9 => ReasonEndInput::Repetition,
                _ => ReasonEndInput::Panic,
            }),
        }
    }
}

/// Only removes frames already cut. Consume the notice before draining until None or the end.
pub struct ClientInput<V, A> {
    events: Consumer<EventWithCutoff<V, A>>,
    shared_value: Arc<Shared>,
}

impl<V, A> ClientInput<V, A> {
    #[must_use]
    pub fn descriptor_notice(&self) -> BorrowedFd<'_> {
        self.shared_value.exit_notice.as_fd()
    }

    /// # Errors
    /// Propagates the descriptor read failure, without changing the pending frames.
    pub fn consume_notice(&self) -> io::Result<bool> {
        self.shared_value.exit_notice.consume()
    }

    /// Registers the thread to wake from its wait as soon as a frame is published: it serves
    /// whoever sleeps with `park` instead of watching the descriptor with `epoll`.
    pub fn register_consumer(&self, threadlet: thread::Thread) {
        self.shared_value.exit_notice.register_consumer(threadlet);
    }

    #[must_use]
    pub fn current_status(&self) -> StateInput {
        self.shared_value.current_status()
    }

    /// FIFO before terminal. None only indicates empty of a service that is still alive.
    /// # Errors
    /// After the published prefix, returns the terminal reason, also on later calls.
    pub fn next_event(&mut self) -> Result<Option<EventWithCutoff<V, A>>, ReasonEndInput> {
        match self.events.receive() {
            Reading::Element(input_event) => return Ok(Some(input_event)),
            Reading::Disconnected => {
                return Err(match self.current_status() {
                    StateInput::Complete(reason_code) => reason_code,
                    _ => ReasonEndInput::Panic,
                });
            }
            Reading::Blank => {}
        }
        if let StateInput::Complete(reason_code) = self.current_status() {
            // The terminal publication follows the last frame: reload the queue after Acquire.
            if let Reading::Element(input_event) = self.events.receive() {
                return Ok(Some(input_event));
            }
            return Err(reason_code);
        }
        Ok(None)
    }
}

impl<V, A> Drop for ClientInput<V, A> {
    fn drop(&mut self) {
        let _ = self.shared_value.halt();
    }
}

struct Resources<V: CutoffImmediate, A: CutoffImmediate> {
    monitor: MonitorKeyboard,
    voice: V,
    audio: A,
    output_result: Producer<EventWithCutoff<V::Error, A::Error>>,
    repeater: Option<Repeater>,
    navigation_grabs: Option<NavigationGrabs>,
}

struct StartService<E> {
    output_result: Producer<E>,
    events: Consumer<E>,
    shared_value: Arc<Shared>,
    notice_monitor: Arc<Alarm>,
    navigation_grabs: Option<NavigationGrabs>,
}

struct EndWork<V, A> {
    reason_code: ReasonEndInput,
    detail: Option<DetailEndInput>,
    no_published: Option<EventWithCutoff<V, A>>,
}

impl<V, A> EndWork<V, A> {
    fn new_item(reason_code: ReasonEndInput) -> Self {
        Self {
            reason_code,
            detail: None,
            no_published: None,
        }
    }
}

struct Return<V: CutoffImmediate, A: CutoffImmediate> {
    resources: Resources<V, A>,
    end_point: EndWork<V::Error, A::Error>,
    request_shutdown: (Option<ErrorShutdownMonitor>, Option<ErrorLoop>),
    error_notice_final: Option<io::Error>,
    crash: Option<Box<dyn Any + Send>>,
}

/// Opens in control and moves prepared resources to the worker. No profiles or captures.
/// # Errors
/// Errors of configuration, memory, opening and `spawn`.
// Keeps controls and typed errors without dynamic dispatch or heap boxing.
#[allow(clippy::type_complexity)]
pub fn start_service_input<V, A>(
    configuration: ConfigurationServiceInput<'_>,
    voice: V,
    audio: A,
) -> Result<(ThreadInput<V, A>, ClientInput<V::Error, A::Error>), ErrorStartInput>
where
    V: CutoffImmediate + Send + 'static,
    A: CutoffImmediate + Send + 'static,
    V::Error: Send + 'static,
    A::Error: Send + 'static,
{
    let startup_state = prepare_start_service(configuration.capacity_output)?;
    let monitor = MonitorKeyboard::open_with_notice(
        configuration.direction_value,
        configuration.monitor,
        configuration.limit_opening,
        monitor_notifier(&startup_state.notice_monitor),
    )?;
    launch_service(configuration, voice, audio, monitor, startup_state, None)
}

/// Opens initial exact captures and confirms them in control before starting the worker. Does not
/// expand masks nor discover keysyms; the caller supplies the complete lists.
/// # Errors
/// Propagates capacity validation, monitor errors, reservations and `spawn` failure.
// Keeps controls and typed errors without dynamic dispatch or heap boxing.
#[allow(clippy::type_complexity)]
pub fn start_service_input_with_shortcuts_exact<V, A>(
    configuration: ConfigurationServiceInput<'_>,
    modifiers: &[u32],
    keystrokes: &[(u32, u32)],
    voice: V,
    audio: A,
) -> Result<(ThreadInput<V, A>, ClientInput<V::Error, A::Error>), ErrorStartInput>
where
    V: CutoffImmediate + Send + 'static,
    A: CutoffImmediate + Send + 'static,
    V::Error: Send + 'static,
    A::Error: Send + 'static,
{
    open_service_exact(configuration, modifiers, keystrokes, voice, audio, None)
}

/// Opens exact captures with explicit local key repetition under its own modifier. Validates and
/// copies the policy in control before opening the monitor; does not change the captures.
/// # Errors
/// Errors of repetition, memory, opening, captures and `spawn`.
#[allow(clippy::type_complexity)]
pub fn start_service_input_with_repetition<V, A>(
    configuration: ConfigurationServiceInput<'_>,
    modifiers: &[u32],
    keystrokes: &[(u32, u32)],
    configuration_repetition: ConfigurationRepetition<'_>,
    voice: V,
    audio: A,
) -> Result<(ThreadInput<V, A>, ClientInput<V::Error, A::Error>), ErrorStartInput>
where
    V: CutoffImmediate + Send + 'static,
    A: CutoffImmediate + Send + 'static,
    V::Error: Send + 'static,
    A::Error: Send + 'static,
{
    let repeater = Repeater::prepare(modifiers, configuration_repetition)?;
    open_service_exact(
        configuration,
        modifiers,
        keystrokes,
        voice,
        audio,
        Some(repeater),
    )
}

#[allow(clippy::type_complexity)]
fn open_service_exact<V, A>(
    configuration: ConfigurationServiceInput<'_>,
    modifiers: &[u32],
    keystrokes: &[(u32, u32)],
    voice: V,
    audio: A,
    repeater: Option<Repeater>,
) -> Result<(ThreadInput<V, A>, ClientInput<V::Error, A::Error>), ErrorStartInput>
where
    V: CutoffImmediate + Send + 'static,
    A: CutoffImmediate + Send + 'static,
    V::Error: Send + 'static,
    A::Error: Send + 'static,
{
    let mut startup_state = prepare_start_service(configuration.capacity_output)?;
    startup_state.navigation_grabs = Some(NavigationGrabs::new(modifiers, keystrokes));
    let monitor = MonitorKeyboard::open_with_shortcuts_exact_with_notice(
        configuration.direction_value,
        configuration.monitor,
        modifiers,
        keystrokes,
        configuration.limit_opening,
        monitor_notifier(&startup_state.notice_monitor),
    )?;
    launch_service(
        configuration,
        voice,
        audio,
        monitor,
        startup_state,
        repeater,
    )
}

fn prepare_start_service<E>(buffer_capacity: usize) -> Result<StartService<E>, ErrorStartInput> {
    let (output_result, events) = create_ring(buffer_capacity)?;
    let shared_value = Arc::new(Shared::new_item()?);
    let notice_monitor = Arc::new(Alarm::new_item().map_err(io::Error::from)?);
    Ok(StartService {
        output_result,
        events,
        shared_value,
        notice_monitor,
        navigation_grabs: None,
    })
}

fn monitor_notifier(
    notice_monitor: &Arc<Alarm>,
) -> impl FnMut() -> io::Result<()> + Send + 'static {
    let callback = Arc::clone(notice_monitor);
    move || callback.wake().map_err(io::Error::from)
}

// Keeps controls and typed errors without dynamic dispatch or heap boxing.
#[allow(clippy::type_complexity)]
fn launch_service<V, A>(
    configuration: ConfigurationServiceInput<'_>,
    voice: V,
    audio: A,
    monitor: MonitorKeyboard,
    startup_state: StartService<EventWithCutoff<V::Error, A::Error>>,
    repeater: Option<Repeater>,
) -> Result<(ThreadInput<V, A>, ClientInput<V::Error, A::Error>), ErrorStartInput>
where
    V: CutoffImmediate + Send + 'static,
    A: CutoffImmediate + Send + 'static,
    V::Error: Send + 'static,
    A::Error: Send + 'static,
{
    let connection = monitor.connection_of_shutdown();
    let (notice_end, end_point) = sync_channel(0);
    let resources = Resources {
        monitor,
        voice,
        audio,
        output_result: startup_state.output_result,
        repeater,
        navigation_grabs: startup_state.navigation_grabs,
    };
    let worker = Arc::clone(&startup_state.shared_value);
    let policy = configuration.policy_cutoff;
    let notice_monitor = startup_state.notice_monitor;
    let threadlet = thread::Builder::new()
        .name("hilo_entrada".to_owned())
        .spawn(move || {
            let return_code = execute_worker(resources, &worker, &notice_monitor, policy);
            drop(notice_end);
            return_code
        })?;
    let client = ClientInput {
        events: startup_state.events,
        shared_value: Arc::clone(&startup_state.shared_value),
    };
    Ok((
        ThreadInput::new_item(threadlet, startup_state.shared_value, connection, end_point),
        client,
    ))
}

fn execute_worker<V: CutoffImmediate, A: CutoffImmediate>(
    mut resources: Resources<V, A>,
    shared_value: &Shared,
    notice: &Alarm,
    policy: PolicyCutoffKeyboard,
) -> Return<V, A> {
    // The closure only lends resources: Monitor, controls and producer survive the unwind.
    let protected = protect_resources(&mut resources, |resources| {
        iteration_loop(resources, shared_value, notice, policy)
    });
    let (end_point, crash) = match protected {
        Ok(end_point) => (end_point, None),
        Err(payload) => (EndWork::new_item(ReasonEndInput::Panic), Some(payload)),
    };
    let request_shutdown = resources.monitor.request_shutdown_service();
    shared_value
        .current_status
        .store(end_point.reason_code as u8, Ordering::Release);
    let error_notice_final = shared_value.exit_notice.wake().err();
    Return {
        resources,
        end_point,
        request_shutdown,
        error_notice_final,
        crash,
    }
}

fn protect_resources<R, T>(
    resources: &mut R,
    work: impl FnOnce(&mut R) -> T,
) -> Result<T, Box<dyn Any + Send>> {
    catch_unwind(AssertUnwindSafe(|| work(resources)))
}

fn iteration_loop<V: CutoffImmediate, A: CutoffImmediate>(
    resources: &mut Resources<V, A>,
    shared_value: &Shared,
    notice: &Alarm,
    policy: PolicyCutoffKeyboard,
) -> EndWork<V::Error, A::Error> {
    let prepare = || -> io::Result<WaitEpoll> {
        let wait_period = WaitEpoll::new_item()?;
        wait_period.add_to_end(notice, 1, false)?;
        wait_period.add_to_end(resources.monitor.descriptor_results_control(), 2, false)?;
        wait_period.add_to_end(&shared_value.notice_stop, CONTROL_WAKE, false)?;
        Ok(wait_period)
    };
    let mut wait_period = match prepare() {
        Ok(wait_period) => wait_period,
        Err(error) => return failure_system(ReasonEndInput::WaitState, error),
    };
    shared_value.current_status.store(1, Ordering::Release);
    loop {
        if shared_value.stoppage.load(Ordering::Acquire) {
            return EndWork::new_item(ReasonEndInput::Stop);
        }
        if let Err(error) = notice.consume() {
            return failure_system(ReasonEndInput::Notice, error.into());
        }
        // A key that comes late must not find a reader key that nobody holds any more.
        if let Err(end_point) = publish_overdue_release(resources, shared_value, policy) {
            return end_point;
        }
        if let Err(end_point) = publish_received(resources, shared_value, policy) {
            return end_point;
        }
        // Draining first avoids repeating a key whose release was already received.
        if let Err(end_point) = publish_repetition(resources, shared_value, policy) {
            return end_point;
        }
        if let Err(end_point) = resources.advance_input_control(shared_value) {
            return end_point;
        }
        if shared_value.stoppage.load(Ordering::Acquire) {
            return EndWork::new_item(ReasonEndInput::Stop);
        }
        if let Err(error) = wait_for_input(&mut wait_period, shared_value, next_wait(resources)) {
            return failure_system(ReasonEndInput::WaitState, error);
        }
    }
}

// Publish every key that has arrived.
fn publish_received<V: CutoffImmediate, A: CutoffImmediate>(
    resources: &mut Resources<V, A>,
    shared_value: &Shared,
    policy: PolicyCutoffKeyboard,
) -> Result<(), EndWork<V::Error, A::Error>> {
    loop {
        if shared_value.stoppage.load(Ordering::Acquire) {
            return Err(EndWork::new_item(ReasonEndInput::Stop));
        }
        let received = resources.monitor.next_received();
        let Some(key) = received.map_err(|error| EndWork {
            reason_code: ReasonEndInput::Monitor,
            detail: Some(DetailEndInput::Monitor(error)),
            no_published: None,
        })?
        else {
            return Ok(());
        };
        resources.settle_table(key);
        publish_event_physical(key.event, resources, shared_value, policy)?;
    }
}

// How long nothing has to be done if no key comes.
fn next_wait<V: CutoffImmediate, A: CutoffImmediate>(
    resources: &Resources<V, A>,
) -> Option<Duration> {
    resources
        .repeater
        .as_ref()
        .and_then(Repeater::next_expiration)
        .into_iter()
        .chain(resources.monitor.state_shortcuts().limit_pending)
        .chain(resources.deadline_hold())
        .min()
        .map(|expiry| expiry.saturating_duration_since(Instant::now()))
}

fn publish_event_physical<V: CutoffImmediate, A: CutoffImmediate>(
    input_event: EventKeyboard,
    resources: &mut Resources<V, A>,
    shared_value: &Shared,
    policy: PolicyCutoffKeyboard,
) -> Result<(), EndWork<V::Error, A::Error>> {
    // A held key must not cut the answer that its first press has started.
    let grabs = resources.navigation_grabs.as_mut();
    if grabs.is_some_and(|grabs| grabs.already_answered(input_event, &shared_value.capture)) {
        return resources.observe_hold(input_event);
    }
    let mut plot = cut_per_event(input_event, policy, &resources.voice, &resources.audio);
    plot.captured_mode = resources.captured_mode();
    shared_value
        .capture
        .observe(resources.passed_mode(), input_event);
    resources.observe_hold(input_event)?;
    if let Some(plot) = continue_repetition(plot, &mut resources.repeater, Instant::now())? {
        publish_frame(
            plot,
            &mut resources.output_result,
            &shared_value.exit_notice,
        )?;
    }
    Ok(())
}

// Give the release of a held key that never came, so that nobody goes on taking it as down.
fn publish_overdue_release<V: CutoffImmediate, A: CutoffImmediate>(
    resources: &mut Resources<V, A>,
    shared_value: &Shared,
    policy: PolicyCutoffKeyboard,
) -> Result<(), EndWork<V::Error, A::Error>> {
    let grabs = resources.navigation_grabs.as_ref();
    match grabs.and_then(|grabs| grabs.held.overdue(Instant::now())) {
        Some(release) => publish_event_physical(release, resources, shared_value, policy),
        None => Ok(()),
    }
}

fn publish_repetition<V: CutoffImmediate, A: CutoffImmediate>(
    resources: &mut Resources<V, A>,
    shared_value: &Shared,
    policy: PolicyCutoffKeyboard,
) -> Result<(), EndWork<V::Error, A::Error>> {
    let mode = resources.captured_mode();
    let Some(repeater) = &mut resources.repeater else {
        return Ok(());
    };
    match repeater.reiterate(Instant::now()) {
        Ok(Some(input_event)) if shared_value.goes_on(input_event, repeater) => {
            let mut event = cut_per_event(input_event, policy, &resources.voice, &resources.audio);
            event.captured_mode = mode;
            publish_frame(
                event,
                &mut resources.output_result,
                &shared_value.exit_notice,
            )
        }
        Ok(_) => Ok(()),
        Err(error) => Err(EndWork {
            reason_code: ReasonEndInput::Repetition,
            detail: Some(DetailEndInput::Repetition(error)),
            no_published: repeater.event_active().map(|input_event| {
                cut_per_event(input_event, policy, &resources.voice, &resources.audio)
            }),
        }),
    }
}

fn failure_system<V, A>(reason_code: ReasonEndInput, error: io::Error) -> EndWork<V, A> {
    EndWork {
        reason_code,
        detail: Some(DetailEndInput::Platform(error)),
        no_published: None,
    }
}

#[cfg(test)]
fn cut_and_publish<V: CutoffImmediate, A: CutoffImmediate>(
    input_event: EventKeyboard,
    policy: PolicyCutoffKeyboard,
    voice: &V,
    audio: &A,
    output_result: &mut Producer<EventWithCutoff<V::Error, A::Error>>,
    notice: &NoticeOutput,
) -> Result<(), EndWork<V::Error, A::Error>> {
    let plot = cut_per_event(input_event, policy, voice, audio);
    publish_frame(plot, output_result, notice)
}

fn continue_repetition<V, A>(
    plot: EventWithCutoff<V, A>,
    repeater: &mut Option<Repeater>,
    currently: Instant,
) -> Result<Option<EventWithCutoff<V, A>>, EndWork<V, A>> {
    let Some(repeater) = repeater else {
        return Ok(Some(plot));
    };
    let alone = plot.captured_mode == OperatingMode::Navigation
        && navigation::moves_web_cursor(plot.input_event.symbol);
    repeater.press_alone(alone);
    match repeater.execute_processing(plot.input_event, currently) {
        Ok(true) => Ok(Some(plot)),
        Ok(false) => {
            if plot.result_cutoff.as_ref().is_some_and(Result::is_err) {
                return Err(EndWork {
                    reason_code: ReasonEndInput::Repetition,
                    detail: Some(DetailEndInput::Repetition(ErrorRepetition::CutoffDuplicate)),
                    no_published: Some(plot),
                });
            }
            Ok(None)
        }
        Err(error) => Err(EndWork {
            reason_code: ReasonEndInput::Repetition,
            detail: Some(DetailEndInput::Repetition(error)),
            no_published: Some(plot),
        }),
    }
}

fn publish_frame<V, A>(
    plot: EventWithCutoff<V, A>,
    output_result: &mut Producer<EventWithCutoff<V, A>>,
    notice: &NoticeOutput,
) -> Result<(), EndWork<V, A>> {
    match output_result.transmit_message(plot) {
        Ok(()) => notice
            .wake()
            .map_err(|error| failure_system(ReasonEndInput::Notice, error)),
        Err(ErrorSending::Filled(plot)) => Err(EndWork {
            reason_code: ReasonEndInput::QueueFull,
            detail: None,
            no_published: Some(plot),
        }),
        Err(ErrorSending::ConsumerClosed(plot)) => Err(EndWork {
            reason_code: ReasonEndInput::ConsumerDisconnected,
            detail: None,
            no_published: Some(plot),
        }),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct Control {
        sequence_cuts: Arc<AtomicUsize>,
        step: u8,
        error: bool,
    }
    impl CutoffImmediate for Control {
        type Error = u8;
        fn cut_off(&self) -> Result<(), u8> {
            let previous = self.sequence_cuts.load(Ordering::SeqCst);
            self.sequence_cuts
                .store(previous * 10 + usize::from(self.step), Ordering::SeqCst);
            if self.error { Err(self.step) } else { Ok(()) }
        }
    }
    fn input_event() -> EventKeyboard {
        EventKeyboard {
            released_resource: false,
            symbol: 97,
            current_status: 0xdead,
            source_code: 42,
            unichar: 0xd800,
        }
    }

    fn repeater() -> Repeater {
        Repeater::prepare(
            &[0xFF63],
            ConfigurationRepetition {
                wait_delay: Duration::from_millis(500),
                interval: Duration::from_millis(40),
                keycaps: &[97],
                alone: &[],
            },
        )
        .unwrap()
    }

    #[test]
    fn invalid_repeat_is_rejected_before_opening_monitor() {
        let sequence_cuts = Arc::new(AtomicUsize::new(0));
        let voice = Control {
            sequence_cuts: Arc::clone(&sequence_cuts),
            step: 2,
            error: false,
        };
        let audio = Control {
            sequence_cuts,
            step: 1,
            error: false,
        };
        let outcome = start_service_input_with_repetition(
            ConfigurationServiceInput {
                direction_value: "direccion-invalida-no-debe-abrirse",
                monitor: ConfigurationMonitor::default(),
                capacity_output: 0,
                policy_cutoff: PolicyCutoffKeyboard::AnyKeystroke,
                limit_opening: Instant::now(),
            },
            &[0xFF63],
            &[],
            ConfigurationRepetition {
                wait_delay: Duration::ZERO,
                interval: Duration::from_millis(40),
                keycaps: &[97],
                alone: &[],
            },
            voice,
            audio,
        );
        assert!(matches!(
            outcome,
            Err(ErrorStartInput::Repetition(ErrorRepetition::DelayZero))
        ));
    }

    #[test]
    fn tracking_failure_preserves_raw_frame_and_both_cutoff_errors() {
        let sequence_cuts = Arc::new(AtomicUsize::new(0));
        let voice = Control {
            sequence_cuts: Arc::clone(&sequence_cuts),
            step: 2,
            error: true,
        };
        let audio = Control {
            sequence_cuts: Arc::clone(&sequence_cuts),
            step: 1,
            error: true,
        };
        let original = EventKeyboard {
            source_code: 0,
            ..input_event()
        };
        let plot = cut_per_event(original, PolicyCutoffKeyboard::AnyKeystroke, &voice, &audio);
        let Err(end_point) = continue_repetition(plot, &mut Some(repeater()), Instant::now())
        else {
            panic!("seguimiento inválido aceptado");
        };
        assert_eq!(sequence_cuts.load(Ordering::SeqCst), 12);
        assert_eq!(end_point.reason_code, ReasonEndInput::Repetition);
        assert!(matches!(
            end_point.detail,
            Some(DetailEndInput::Repetition(ErrorRepetition::CodeAbsent))
        ));
        let plot = end_point.no_published.unwrap();
        assert_eq!(plot.input_event, original);
        assert_eq!(
            plot.result_cutoff,
            Some(Err(application_layer::ErrorCutoff {
                voice: Some(2),
                audio: Some(1)
            }))
        );
    }

    #[test]
    fn terminal_cutoff_failure_preserves_frame_before_duplicate_is_omitted() {
        for error in [false, true] {
            let sequence_cuts = Arc::new(AtomicUsize::new(0));
            let voice = Control {
                sequence_cuts: Arc::clone(&sequence_cuts),
                step: 2,
                error,
            };
            let audio = Control {
                sequence_cuts: Arc::clone(&sequence_cuts),
                step: 1,
                error,
            };
            let currently = Instant::now();
            let mut repeater = Some(repeater());
            let current_status = repeater.as_mut().unwrap();
            current_status
                .execute_processing(
                    EventKeyboard {
                        symbol: 0xFF63,
                        source_code: 118,
                        ..input_event()
                    },
                    currently,
                )
                .unwrap();
            current_status
                .execute_processing(input_event(), currently)
                .unwrap();
            let expiry = current_status.next_expiration();
            let plot = cut_per_event(
                input_event(),
                PolicyCutoffKeyboard::AnyKeystroke,
                &voice,
                &audio,
            );
            let outcome = continue_repetition(plot, &mut repeater, currently);
            assert_eq!(sequence_cuts.load(Ordering::SeqCst), 12);
            assert_eq!(repeater.as_ref().unwrap().next_expiration(), expiry);
            if error {
                let Err(end_point) = outcome else {
                    panic!("fallo de corte duplicado perdido");
                };
                assert_eq!(end_point.reason_code, ReasonEndInput::Repetition);
                assert!(matches!(
                    end_point.detail,
                    Some(DetailEndInput::Repetition(ErrorRepetition::CutoffDuplicate))
                ));
                let plot = end_point.no_published.unwrap();
                assert_eq!(plot.input_event, input_event());
                assert_eq!(
                    plot.result_cutoff,
                    Some(Err(application_layer::ErrorCutoff {
                        voice: Some(2),
                        audio: Some(1)
                    }))
                );
            } else {
                assert!(matches!(outcome, Ok(None)));
            }
        }
    }

    #[test]
    fn publishes_after_both_cutoffs_preserves_errors_and_cuts_with_full_queue() {
        for error_audio in [false, true] {
            for error_speech in [false, true] {
                let sequence_cuts = Arc::new(AtomicUsize::new(0));
                let audio = Control {
                    sequence_cuts: Arc::clone(&sequence_cuts),
                    step: 1,
                    error: error_audio,
                };
                let voice = Control {
                    sequence_cuts: Arc::clone(&sequence_cuts),
                    step: 2,
                    error: error_speech,
                };
                let (mut producer, mut consumer) = create_ring(1).unwrap();
                let notice = NoticeOutput::new_item().unwrap();
                assert!(
                    cut_and_publish(
                        input_event(),
                        PolicyCutoffKeyboard::AnyKeystroke,
                        &voice,
                        &audio,
                        &mut producer,
                        &notice
                    )
                    .is_ok()
                );
                assert_eq!(sequence_cuts.load(Ordering::SeqCst), 12);
                let Err(end_point) = cut_and_publish(
                    input_event(),
                    PolicyCutoffKeyboard::AnyKeystroke,
                    &voice,
                    &audio,
                    &mut producer,
                    &notice,
                ) else {
                    panic!("cola llena");
                };
                assert_eq!(sequence_cuts.load(Ordering::SeqCst), 1212);
                assert_eq!(end_point.reason_code, ReasonEndInput::QueueFull);
                assert_eq!(end_point.no_published.unwrap().input_event, input_event());
                let Reading::Element(delivered_value) = consumer.receive() else {
                    panic!("trama publicada");
                };
                assert_eq!(delivered_value.input_event, input_event());
                let outcome = delivered_value.result_cutoff.unwrap();
                if error_audio || error_speech {
                    let failure = outcome.unwrap_err();
                    assert_eq!(failure.audio, error_audio.then_some(1));
                    assert_eq!(failure.voice, error_speech.then_some(2));
                } else {
                    assert!(outcome.is_ok());
                }
            }
        }
    }

    #[test]
    fn getter_drains_fifo_before_terminal_without_cutting_again() {
        let shared_value = Arc::new(Shared::new_item().unwrap());
        let (mut producer, consumer) = create_ring::<EventWithCutoff<u8, u8>>(1).unwrap();
        producer
            .transmit_message(EventWithCutoff {
                input_event: input_event(),
                captured_mode: domain::OperatingMode::Focus,
                result_cutoff: None,
                answered: false,
            })
            .unwrap();
        shared_value
            .current_status
            .store(ReasonEndInput::QueueFull as u8, Ordering::Release);
        let mut client = ClientInput {
            events: consumer,
            shared_value,
        };
        assert_eq!(
            client.next_event().unwrap().unwrap().input_event,
            input_event()
        );
        assert_eq!(client.next_event(), Err(ReasonEndInput::QueueFull));
        assert_eq!(client.next_event(), Err(ReasonEndInput::QueueFull));
    }

    #[test]
    fn client_drop_wakes_real_wait_without_requesting_stop_from_handle() {
        let shared_value = Arc::new(Shared::new_item().unwrap());
        let (_producer, consumer) = create_ring::<EventWithCutoff<u8, u8>>(1).unwrap();
        let client = ClientInput {
            events: consumer,
            shared_value: Arc::clone(&shared_value),
        };
        let prepared_item = Arc::new(std::sync::Barrier::new(2));
        let barrier = Arc::clone(&prepared_item);
        let work = Arc::clone(&shared_value);
        let threadlet = thread::spawn(move || {
            let mut wait_period = WaitEpoll::new_item().unwrap();
            wait_period.add_to_end(&work.notice_stop, 3, false).unwrap();
            barrier.wait();
            while !work.stoppage.load(Ordering::Acquire) {
                wait_period.wait_until_ready(None).unwrap();
            }
            work.exit_notice.wake().unwrap();
        });
        prepared_item.wait();
        drop(client);
        let term = ffi_linux::wait_socket(
            &shared_value.exit_notice,
            ffi_linux::InterestSocket::Reading,
            Instant::now() + Duration::from_secs(2),
        )
        .is_ok();
        if !term {
            shared_value.halt().unwrap();
        }
        threadlet.join().unwrap();
        assert!(term, "Drop no despertó al trabajador");
    }

    struct MarkDrop {
        possessor: thread::ThreadId,
        outside: Arc<AtomicBool>,
        quantity: Arc<AtomicUsize>,
    }
    impl Drop for MarkDrop {
        fn drop(&mut self) {
            if thread::current().id() != self.possessor {
                self.outside.store(true, Ordering::SeqCst);
            }
            self.quantity.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn barrier_returns_resources_and_payload_without_destroying_them_in_worker() {
        let outside = Arc::new(AtomicBool::new(false));
        let quantity = Arc::new(AtomicUsize::new(0));
        let runtime_resource = MarkDrop {
            possessor: thread::current().id(),
            outside: Arc::clone(&outside),
            quantity: Arc::clone(&quantity),
        };
        let payload = MarkDrop {
            possessor: thread::current().id(),
            outside: Arc::clone(&outside),
            quantity: Arc::clone(&quantity),
        };
        let threadlet = thread::spawn(move || {
            let mut runtime_resource = runtime_resource;
            let outcome = protect_resources(&mut runtime_resource, |_| -> () {
                std::panic::panic_any(payload);
            });
            (runtime_resource, outcome)
        });
        let (runtime_resource, outcome) = threadlet.join().unwrap();
        assert_eq!(quantity.load(Ordering::SeqCst), 0);
        drop(outcome.unwrap_err());
        drop(runtime_resource);
        assert_eq!(quantity.load(Ordering::SeqCst), 2);
        assert!(!outside.load(Ordering::SeqCst));
    }
    #[test]
    fn no_cutoff_observes_already_published_event() {
        use std::cell::RefCell;
        struct Observer<'a>(&'a RefCell<Consumer<EventWithCutoff<(), ()>>>);
        impl CutoffImmediate for Observer<'_> {
            type Error = ();
            fn cut_off(&self) -> Result<(), ()> {
                assert!(
                    matches!(self.0.borrow_mut().receive(), Reading::Blank),
                    "se publicó la tecla antes de terminar los cortes"
                );
                Ok(())
            }
        }
        let (mut producer, consumer) = create_ring(1).unwrap();
        let screen_reader = RefCell::new(consumer);
        let observer = Observer(&screen_reader);
        let notice = NoticeOutput::new_item().unwrap();
        assert!(
            cut_and_publish(
                input_event(),
                PolicyCutoffKeyboard::AnyKeystroke,
                &observer,
                &observer,
                &mut producer,
                &notice
            )
            .is_ok()
        );
        let Reading::Element(delivered_value) = screen_reader.borrow_mut().receive() else {
            panic!("falta el evento posterior al corte");
        };
        assert_eq!(delivered_value.result_cutoff, Some(Ok(())));
    }
}
