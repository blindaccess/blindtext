//! Linux probe for the immediate cut associated with each keyboard event.

#[cfg(target_os = "linux")]
#[path = "keyboard_common/mod.rs"]
mod keyboard_common;

#[cfg(target_os = "linux")]
#[path = "keyboard_common/cutoff.rs"]
mod protocol_cutoff;

#[cfg(target_os = "linux")]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
#[allow(clippy::result_large_err)] // keeps the errors of the monitor inline.
mod linux {
    use crate::keyboard_common::{self as common, Outcome};
    use crate::protocol_cutoff::{Codes, EVENTS_CUTOFF, EventCutoff, require_cut};
    use domain::PolicyCutoffKeyboard;
    use ffi_linux::{Alarm, WaitEpoll};
    use infrastructure_wayland::input_cutoff::EventWithCutoff;
    use infrastructure_wayland::{ConfigurationMonitor, MonitorKeyboard};
    use std::cell::Cell;
    use std::os::fd::AsFd;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    type Delivered = EventWithCutoff<&'static str, &'static str>;

    const MARK_AUDIO: u8 = 1;
    const MARK_VOICE: u8 = 2;

    /// The cuts in the order they were made.
    #[derive(Default)]
    struct Trace {
        order: Cell<[u8; 8]>,
        length: Cell<usize>,
    }

    impl Trace {
        fn register(&self, mark: u8) -> Result<(), &'static str> {
            let mut order = self.order.get();
            let index = self.length.get();
            *order.get_mut(index).ok_or("traza llena")? = mark;
            self.order.set(order);
            self.length.set(index + 1);
            Ok(())
        }

        /// So many cuts so far, each one of the audio first and then of the voice.
        fn check(&self, cuts: usize) -> Result<(), std::io::Error> {
            common::require(self.length.get() == cuts * 2, "teclado.cortes_no_coinciden")?;
            let order = self.order.get();
            let is_ordered = order[..cuts * 2]
                .chunks(2)
                .all(|cut| cut == [MARK_AUDIO, MARK_VOICE]);
            common::require(is_ordered, "teclado.audio_no_se_corto_primero")
        }
    }

    /// A control that only leaves its mark.
    struct Control<'a> {
        trace: &'a Trace,
        mark: u8,
    }

    impl application_layer::CutoffImmediate for Control<'_> {
        type Error = &'static str;

        fn cut_off(&self) -> Result<(), Self::Error> {
            self.trace.register(self.mark)
        }
    }

    struct Probe<'a> {
        monitor: MonitorKeyboard,
        notice: Arc<Alarm>,
        wait: WaitEpoll,
        policy: PolicyCutoffKeyboard,
        voice: Control<'a>,
        audio: Control<'a>,
        limit: Instant,
    }

    pub(super) fn execute() -> Outcome {
        let (policy, cuts_expected) = match std::env::var("BLINDTEXT_PRUEBA_CAPTURA").as_deref() {
            Ok("corte-todas") => (PolicyCutoffKeyboard::AnyKeystroke, 4),
            Ok("corte-control") => (PolicyCutoffKeyboard::OnlyControl, 2),
            _ => return Err(common::failure("teclado.modo_invalido").into()),
        };
        let runtime = common::validate_session_private()?;
        let trace = Trace::default();
        let mut probe = Probe::open(policy, &trace)?;
        common::control_positive();
        common::say("preparado")?;
        let cuts = check_events(&mut probe, &trace)?;
        common::require(cuts == cuts_expected, "teclado.total_de_cortes_invalido")?;
        common::say(&format!("cortes comprobados: {cuts}"))?;
        common::close(probe.monitor, &runtime, "corte cerrado")
    }

    /// Each event of the injector with its cut; returns how many there were.
    fn check_events(probe: &mut Probe<'_>, trace: &Trace) -> Outcome<usize> {
        let policy = probe.policy;
        let mut codes = Codes::default();
        let mut cuts = 0;
        for (index, expected) in EVENTS_CUTOFF.into_iter().enumerate() {
            let delivered = probe.next_event()?;
            cuts += usize::from(expected.must_cut(policy));
            check_event(&delivered, expected, policy, &mut codes)?;
            trace.check(cuts)?;
            common::say(&format!("evento {index}"))?;
        }
        Ok(cuts)
    }

    fn check_event(
        delivered: &Delivered,
        expected: EventCutoff,
        policy: PolicyCutoffKeyboard,
        codes: &mut Codes,
    ) -> Result<(), std::io::Error> {
        require_cut(expected.must_cut(policy), delivered.result_cutoff.as_ref())?;
        expected.validate(delivered.input_event, codes)
    }

    impl<'a> Probe<'a> {
        fn open(policy: PolicyCutoffKeyboard, trace: &'a Trace) -> Outcome<Self> {
            let limit = Instant::now() + Duration::from_secs(15);
            let notice = Arc::new(Alarm::new()?);
            let alarm = Arc::clone(&notice);
            let monitor = MonitorKeyboard::open_with_notice(
                &std::env::var("DBUS_SESSION_BUS_ADDRESS")?,
                ConfigurationMonitor::default(),
                limit,
                move || alarm.wake().map_err(std::io::Error::from),
            )?;
            let wait = WaitEpoll::new()?;
            wait.add_to_end(notice.as_fd(), 1, false)?;
            wait.add_to_end(monitor.descriptor_results_control(), 2, false)?;
            let control = |mark| Control { trace, mark };
            Ok(Self {
                monitor,
                notice,
                wait,
                policy,
                voice: control(MARK_VOICE),
                audio: control(MARK_AUDIO),
                limit,
            })
        }

        /// The next event with its cut; the getter is the first consuming action on it.
        fn next_event(&mut self) -> Outcome<Delivered> {
            loop {
                // Clearing before the drain avoids losing the notice between None and the wait.
                self.notice.consume()?;
                // The getter collects results, but does not clear its notice descriptor.
                self.monitor
                    .handle_control(Instant::now(), Duration::from_secs(2))?;
                let monitor = &mut self.monitor;
                let (policy, voice, audio) = (self.policy, &self.voice, &self.audio);
                let event = common::without_reserving("teclado.getter_con_corte_reservo", || {
                    monitor.next_event_with_cutoff(policy, voice, audio)
                })??;
                if let Some(event) = event {
                    return Ok(event);
                }
                let left = self
                    .limit
                    .checked_duration_since(Instant::now())
                    .ok_or_else(|| common::failure("teclado.evento_vencido"))?;
                self.wait.wait_until_ready(Some(left))?;
            }
        }
    }
}
