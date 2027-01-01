//! Passive worker: cuts at input and publishes frames without turning them into commands.
#![allow(clippy::result_large_err)] // Keeps whole errors without a box in the path of the input.

mod client;
mod close_out;
mod conditions;
mod held_key;
mod navigation;
mod publishing;

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};
use std::{io, thread};

use crate::repetition::{ConfigurationRepetition, Repeater};
use crate::shortcuts::Shortcuts;
use crate::{ErrorShutdownMonitor, EventWithCutoff, MonitorKeyboard};
use application_layer::CutoffImmediate;
use client::Shared;
use concurrency::{Consumer, Producer, create_ring};
use domain::PolicyCutoffKeyboard;
use ffi_linux::{Alarm, WaitEpoll};
use infrastructure_dbus::ErrorLoop;
use navigation::{CONTROL_WAKE, NavigationGrabs, wait_for_input};
use publishing::{
    EndWork, failure_system, publish_overdue_release, publish_received, publish_repetition,
};

pub use client::ClientInput;
pub use close_out::{EndServiceInput, ErrorThreadInput, ThreadInput};
pub use conditions::{
    ConfigurationServiceInput, DetailEndInput, ErrorStartInput, ReasonEndInput, StateInput,
};

struct Resources<V: CutoffImmediate, A: CutoffImmediate> {
    monitor: MonitorKeyboard,
    voice: V,
    audio: A,
    output_result: Producer<EventWithCutoff<V::Error, A::Error>>,
    repeater: Option<Repeater>,
    navigation_grabs: Option<NavigationGrabs>,
}

struct PreparedStart<E> {
    repeater: Option<Repeater>,
    output_result: Producer<E>,
    events: Consumer<E>,
    shared_value: Arc<Shared>,
    notice_monitor: Arc<Alarm>,
    navigation_grabs: Option<NavigationGrabs>,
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
    launch_service(configuration, (voice, audio), monitor, startup_state)
}

/// Opens the initial captures and confirms them in control before starting the worker. Does not
/// discover keysyms; the caller supplies the complete lists.
/// # Errors
/// Propagates capacity validation, monitor errors, reservations and `spawn` failure.
// Keeps controls and typed errors without dynamic dispatch or heap boxing.
#[allow(clippy::type_complexity)]
pub fn start_service_input_with_shortcuts<V, A>(
    configuration: ConfigurationServiceInput<'_>,
    shortcuts: Shortcuts<'_>,
    voice: V,
    audio: A,
) -> Result<(ThreadInput<V, A>, ClientInput<V::Error, A::Error>), ErrorStartInput>
where
    V: CutoffImmediate + Send + 'static,
    A: CutoffImmediate + Send + 'static,
    V::Error: Send + 'static,
    A::Error: Send + 'static,
{
    open_service(configuration, shortcuts, (voice, audio), None)
}

/// Opens exact captures with explicit local key repetition under its own modifier. Validates and
/// copies the policy in control before opening the monitor; does not change the captures.
/// # Errors
/// Errors of repetition, memory, opening, captures and `spawn`.
#[allow(clippy::type_complexity)]
pub fn start_service_input_with_repetition<V, A>(
    configuration: ConfigurationServiceInput<'_>,
    shortcuts: Shortcuts<'_>,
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
    let repeater = Repeater::prepare_every(shortcuts, configuration_repetition)?;
    open_service(configuration, shortcuts, (voice, audio), Some(repeater))
}

#[allow(clippy::type_complexity)]
fn open_service<V, A>(
    configuration: ConfigurationServiceInput<'_>,
    shortcuts: Shortcuts<'_>,
    controls: (V, A),
    repeater: Option<Repeater>,
) -> Result<(ThreadInput<V, A>, ClientInput<V::Error, A::Error>), ErrorStartInput>
where
    V: CutoffImmediate + Send + 'static,
    A: CutoffImmediate + Send + 'static,
    V::Error: Send + 'static,
    A::Error: Send + 'static,
{
    let mut startup_state = prepare_start_service(configuration.capacity_output)?;
    startup_state.navigation_grabs = Some(NavigationGrabs::new(
        shortcuts.modifiers,
        shortcuts.keystrokes,
    ));
    startup_state.repeater = repeater;
    let monitor = MonitorKeyboard::open_with_shortcuts_and_notice(
        configuration.direction_value,
        configuration.monitor,
        shortcuts,
        configuration.limit_opening,
        monitor_notifier(&startup_state.notice_monitor),
    )?;
    launch_service(configuration, controls, monitor, startup_state)
}

fn prepare_start_service<E>(buffer_capacity: usize) -> Result<PreparedStart<E>, ErrorStartInput> {
    let (output_result, events) = create_ring(buffer_capacity)?;
    let shared_value = Arc::new(Shared::new()?);
    let notice_monitor = Arc::new(Alarm::new().map_err(io::Error::from)?);
    Ok(PreparedStart {
        output_result,
        events,
        shared_value,
        notice_monitor,
        repeater: None,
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
    controls: (V, A),
    monitor: MonitorKeyboard,
    startup_state: PreparedStart<EventWithCutoff<V::Error, A::Error>>,
) -> Result<(ThreadInput<V, A>, ClientInput<V::Error, A::Error>), ErrorStartInput>
where
    V: CutoffImmediate + Send + 'static,
    A: CutoffImmediate + Send + 'static,
    V::Error: Send + 'static,
    A::Error: Send + 'static,
{
    let connection = monitor.connection_of_shutdown();
    let (notice_end, end_point) = sync_channel(0);
    let (voice, audio) = controls;
    let resources = Resources {
        monitor,
        voice,
        audio,
        output_result: startup_state.output_result,
        repeater: startup_state.repeater,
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
        ThreadInput::new(threadlet, startup_state.shared_value, connection, end_point),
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
        Err(payload) => (EndWork::new(ReasonEndInput::Panic), Some(payload)),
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
        let wait_period = WaitEpoll::new()?;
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
            return EndWork::new(ReasonEndInput::Stop);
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
            return EndWork::new(ReasonEndInput::Stop);
        }
        if let Err(error) = wait_for_input(&mut wait_period, shared_value, next_wait(resources)) {
            return failure_system(ReasonEndInput::WaitState, error);
        }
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::publishing::{cut_if_new, publish_event_physical};
    use super::*;
    use crate::ConfigurationMonitor;
    use crate::input_cutoff::cut_per_event;
    use crate::repetition::ErrorRepetition;
    use concurrency::Reading;
    use domain::{KeyEvent, OperatingMode};
    use std::sync::atomic::AtomicBool;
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
    /// The ways of a key to the loop, which cut and publish each on its own.
    #[derive(Clone, Copy, Debug)]
    enum Route {
        Physical,
        Repetition,
    }

    /// What the worker needs to publish by a route, with the peer that keeps its monitor open.
    struct Work<V: CutoffImmediate, A: CutoffImmediate> {
        resources: Resources<V, A>,
        shared: Shared,
        route: Route,
        _peer: std::os::unix::net::UnixStream,
    }

    impl<V: CutoffImmediate, A: CutoffImmediate> Work<V, A> {
        fn new(
            route: Route,
            (voice, audio): (V, A),
            output_result: Producer<EventWithCutoff<V::Error, A::Error>>,
        ) -> Self {
            let (monitor, peer) = crate::monitor::shortcut_update_tests::scenario();
            let repeater = matches!(route, Route::Repetition).then(|| {
                // the reader key and the letter have been down for a long time
                let mut repeater = repeater();
                let long_ago = Instant::now().checked_sub(Duration::from_secs(1)).unwrap();
                let reader_key = KeyEvent {
                    symbol: 0xFF63,
                    source_code: 118,
                    ..key_event()
                };
                for event in [reader_key, key_event()] {
                    assert!(repeater.execute_processing(event, long_ago).unwrap());
                }
                repeater
            });
            let resources = Resources {
                monitor,
                voice,
                audio,
                output_result,
                repeater,
                navigation_grabs: None,
            };
            Self {
                resources,
                shared: Shared::new().unwrap(),
                route,
                _peer: peer,
            }
        }

        fn publish(&mut self) -> Result<(), EndWork<V::Error, A::Error>> {
            let (resources, shared) = (&mut self.resources, &self.shared);
            let policy = PolicyCutoffKeyboard::AnyKeystroke;
            match self.route {
                Route::Physical => publish_event_physical(key_event(), resources, shared, policy),
                Route::Repetition => {
                    let due = resources.repeater.as_ref().unwrap().next_expiration();
                    let left = due.unwrap().saturating_duration_since(Instant::now());
                    thread::sleep(left);
                    publish_repetition(resources, shared, policy)
                }
            }
        }
    }

    const ROUTES: [Route; 2] = [Route::Physical, Route::Repetition];

    fn key_event() -> KeyEvent {
        KeyEvent {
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
            Shortcuts::exact(&[0xFF63], &[]),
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
        let original = KeyEvent {
            source_code: 0,
            ..key_event()
        };
        let cut = || cut_per_event(original, PolicyCutoffKeyboard::AnyKeystroke, &voice, &audio);
        let key = (original, OperatingMode::Focus);
        let Err(end_point) = cut_if_new(key, &mut Some(repeater()), Instant::now(), cut) else {
            panic!("seguimiento inválido aceptado");
        };
        assert_eq!(sequence_cuts.load(Ordering::SeqCst), 12);
        assert_eq!(end_point.reason_code, ReasonEndInput::Repetition);
        assert!(matches!(
            end_point.detail,
            Some(DetailEndInput::Repetition(ErrorRepetition::CodeAbsent))
        ));
        let plot = end_point.no_published.unwrap();
        assert_eq!(plot.key, original);
        assert_eq!(
            plot.result_cutoff,
            Some(Err(application_layer::ErrorCutoff {
                voice: Some(2),
                audio: Some(1)
            }))
        );
    }

    // The compositor repeats a key that the reader repeats too: only its first press cuts.
    #[test]
    fn a_native_repetition_does_not_cut_the_answer() {
        let sequence_cuts = Arc::new(AtomicUsize::new(0));
        let control = |step| Control {
            sequence_cuts: Arc::clone(&sequence_cuts),
            step,
            error: false,
        };
        let (audio, voice) = (control(1), control(2));
        let now = Instant::now();
        let mut repeater = Some(repeater());
        let mut press = |symbol, source_code, released_resource| {
            let event = KeyEvent {
                symbol,
                source_code,
                released_resource,
                ..key_event()
            };
            let cut = || cut_per_event(event, PolicyCutoffKeyboard::AnyKeystroke, &voice, &audio);
            sequence_cuts.store(0, Ordering::SeqCst);
            let outcome = cut_if_new((event, OperatingMode::Focus), &mut repeater, now, cut);
            let is_published = outcome.is_ok_and(|plot| plot.is_some());
            (is_published, sequence_cuts.load(Ordering::SeqCst))
        };
        assert_eq!(press(0xFF63, 118, false), (true, 12));
        assert_eq!(press(97, 42, false), (true, 12));
        for _ in 0..3 {
            assert_eq!(press(97, 42, false), (false, 0));
        }
        assert!(press(97, 42, true).0);
        assert_eq!(press(98, 43, false), (true, 12));
    }

    #[test]
    fn publishes_after_both_cutoffs_preserves_errors_and_cuts_with_full_queue() {
        let errors = [(false, false), (false, true), (true, false), (true, true)];
        for (route, errors) in ROUTES
            .into_iter()
            .flat_map(|route| errors.map(|e| (route, e)))
        {
            let (error_audio, error_speech) = errors;
            let sequence_cuts = Arc::new(AtomicUsize::new(0));
            let control = |step, error| Control {
                sequence_cuts: Arc::clone(&sequence_cuts),
                step,
                error,
            };
            let controls = (control(2, error_speech), control(1, error_audio));
            let (producer, mut consumer) = create_ring(1).unwrap();
            let mut work = Work::new(route, controls, producer);
            assert!(work.publish().is_ok(), "{route:?}");
            assert_eq!(sequence_cuts.load(Ordering::SeqCst), 12, "{route:?}");
            let Err(end_point) = work.publish() else {
                panic!("cola llena");
            };
            assert_eq!(sequence_cuts.load(Ordering::SeqCst), 1212, "{route:?}");
            assert_eq!(end_point.reason_code, ReasonEndInput::QueueFull);
            assert_eq!(end_point.no_published.unwrap().key, key_event());
            let Reading::Element(delivered_value) = consumer.receive() else {
                panic!("trama publicada");
            };
            assert_eq!(delivered_value.key, key_event());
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

    #[test]
    fn getter_drains_fifo_before_terminal_without_cutting_again() {
        let shared_value = Arc::new(Shared::new().unwrap());
        let (mut producer, consumer) = create_ring::<EventWithCutoff<u8, u8>>(1).unwrap();
        producer
            .transmit_message(EventWithCutoff {
                key: key_event(),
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
        assert_eq!(client.next_event().unwrap().unwrap().key, key_event());
        assert_eq!(client.next_event(), Err(ReasonEndInput::QueueFull));
        assert_eq!(client.next_event(), Err(ReasonEndInput::QueueFull));
    }

    #[test]
    fn client_drop_wakes_real_wait_without_requesting_stop_from_handle() {
        let shared_value = Arc::new(Shared::new().unwrap());
        let (_producer, consumer) = create_ring::<EventWithCutoff<u8, u8>>(1).unwrap();
        let client = ClientInput {
            events: consumer,
            shared_value: Arc::clone(&shared_value),
        };
        let work = Arc::clone(&shared_value);
        let threadlet = thread::spawn(move || {
            let mut wait_period = WaitEpoll::new().unwrap();
            wait_period.add_to_end(&work.notice_stop, 3, false).unwrap();
            // the notice stays, so it does not matter which one of both comes first
            let limit = Some(Duration::from_secs(2));
            let woken = wait_period.wait_until_ready(limit).unwrap();
            !woken.is_empty() && work.stoppage.load(Ordering::Acquire)
        });
        drop(client);
        assert!(threadlet.join().unwrap(), "Drop no despertó al trabajador");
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
        #[derive(Clone, Copy)]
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
        for route in ROUTES {
            let (producer, consumer) = create_ring(1).unwrap();
            let screen_reader = RefCell::new(consumer);
            let observer = Observer(&screen_reader);
            let mut work = Work::new(route, (observer, observer), producer);
            assert!(work.publish().is_ok());
            let Reading::Element(delivered_value) = screen_reader.borrow_mut().receive() else {
                panic!("falta el evento posterior al corte");
            };
            assert_eq!(delivered_value.result_cutoff, Some(Ok(())), "{route:?}");
        }
    }
}
