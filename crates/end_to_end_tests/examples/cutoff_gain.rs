//! Compare when the passive evdev reader and the desktop keyboard monitor cut speech for the same key.
//!
//! Usage: `cutoff_gain PRESSES`. It types with its own virtual keyboard and needs a free monitor.
#![forbid(unsafe_code)]

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[path = "support/cutoff_trials.rs"]
mod cutoff_trials;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod linux {
    use super::cutoff_trials::{Clock, Waits, distance, report, series};
    use application_layer::CutoffImmediate;
    use domain::PolicyCutoffKeyboard::AnyKeystroke;
    use ffi_linux::{
        ConfigurationKeyboardVirtual, InterestSocket, KeyboardVirtual, ResultEmptyingVirtual,
        StateKeyVirtual, wait_socket,
    };
    use infrastructure_input::{ConfigurationCutoffPassive, ReaderPassiveCutoff};
    use infrastructure_wayland::{ConfigurationMonitor, MonitorKeyboard};
    use std::{
        convert::Infallible,
        error::Error,
        os::fd::AsFd,
        path::Path,
        sync::atomic::{AtomicBool, Ordering},
        thread,
        time::{Duration, Instant},
    };

    type Outcome<T> = Result<T, Box<dyn Error + Send + Sync>>;
    const LETTER: u16 = 45;
    // The symbol of that letter in every layout that the desktops of the tests have.
    const SYMBOL: u32 = 'x' as u32;
    const HOLD: Duration = Duration::from_millis(35);
    const WAITS: Waits = Waits {
        answer: Duration::from_millis(500),
        silence: HOLD,
    };

    impl CutoffImmediate for Clock {
        type Error = Infallible;
        fn cut_off(&self) -> Result<(), Infallible> {
            self.stamp();
            Ok(())
        }
    }

    /// Control for the half of the cut that is not timed.
    struct Ignored;

    impl CutoffImmediate for Ignored {
        type Error = Infallible;
        fn cut_off(&self) -> Result<(), Infallible> {
            Ok(())
        }
    }

    // Find the event node of the virtual keyboard once udev publishes it.
    fn event_index(keyboard: &KeyboardVirtual) -> Outcome<u32> {
        let folder = Path::new("/sys/devices/virtual/input").join(keyboard.sysname());
        let limit = Instant::now() + Duration::from_secs(3);
        while Instant::now() < limit {
            for entry in std::fs::read_dir(&folder).into_iter().flatten() {
                let name = entry?.file_name();
                let index = name.to_str().and_then(|name| name.strip_prefix("event"));
                if let Some(index) = index {
                    // Wait for the permissions and for the desktop to open the keyboard.
                    thread::sleep(Duration::from_secs(2));
                    return Ok(index.parse()?);
                }
            }
            thread::sleep(Duration::from_millis(10));
        }
        Err("the virtual keyboard has no event node".into())
    }

    // Send one key state completely.
    fn send(keyboard: &mut KeyboardVirtual, state: StateKeyVirtual) -> Outcome<()> {
        keyboard.enqueue_key(LETTER, state)?;
        let limit = Instant::now() + Duration::from_secs(1);
        while keyboard.empty_pending()? != ResultEmptyingVirtual::CompleteItem {
            wait_socket(keyboard.as_fd(), InterestSocket::Writing, limit)?;
        }
        Ok(())
    }

    // Type every letter, and give the instants of the presses that both of them cut.
    fn type_keys(
        mut keyboard: KeyboardVirtual,
        presses: usize,
        clocks: [&Clock; 2],
    ) -> Outcome<Vec<[Instant; 3]>> {
        series(clocks, &WAITS, presses, || {
            send(&mut keyboard, StateKeyVirtual::PressedKey)?;
            thread::sleep(HOLD);
            send(&mut keyboard, StateKeyVirtual::ReleasedResource)
        })
    }

    // Cut from the passive reader, which only hears the virtual keyboard, until typing ends.
    fn read_passively(
        mut reader: ReaderPassiveCutoff,
        clock: &Clock,
        typing: &AtomicBool,
    ) -> Outcome<()> {
        while typing.load(Ordering::Acquire) {
            let limit = Instant::now() + Duration::from_millis(200);
            let descriptor = reader.descriptor().ok_or("the passive reader closed")?;
            if wait_socket(descriptor, InterestSocket::Reading, limit).is_ok() {
                let _ = reader.manage(clock, &Ignored);
            }
        }
        Ok(())
    }

    // Cut from the desktop monitor, woken by its notice as in the reader, until typing ends. It hears
    // every keyboard, so a cut is only published once its key is known.
    fn read_monitor(
        monitor: &mut MonitorKeyboard,
        clock: &Clock,
        typing: &AtomicBool,
    ) -> Outcome<()> {
        let heard = Clock::default();
        while typing.load(Ordering::Acquire) {
            let received = monitor
                .next_event_with_cutoff(AnyKeystroke, &heard, &Ignored)
                .map_err(|_| "the desktop monitor failed")?;
            let symbol = received
                .as_ref()
                .map(|received| received.input_event.symbol);
            clock.take_from(&heard, symbol == Some(SYMBOL));
            if received.is_none() {
                thread::park_timeout(Duration::from_millis(200));
            }
        }
        Ok(())
    }

    // Open the desktop monitor so that its notice wakes this thread.
    fn open_monitor() -> Outcome<MonitorKeyboard> {
        let consumer = thread::current();
        MonitorKeyboard::open_with_notice(
            &std::env::var("DBUS_SESSION_BUS_ADDRESS")?,
            ConfigurationMonitor::default(),
            Instant::now() + Duration::from_secs(5),
            move || {
                consumer.unpark();
                Ok(())
            },
        )
        .map_err(|error| error.to_string().into())
    }

    // Type once and time both cuts of every press.
    pub(super) fn measure(presses: usize) -> Outcome<()> {
        let codes: Vec<u16> = (1..=127).collect();
        let configuration = ConfigurationKeyboardVirtual::new_instance("cutoff-gain", &codes)?;
        let keyboard = KeyboardVirtual::make(&configuration)?;
        let index = event_index(&keyboard)?;
        let passive = ConfigurationCutoffPassive::activated(index, AnyKeystroke, &[29, 97])?;
        let reader = ReaderPassiveCutoff::open_resource(passive)?.ok_or("passive cut disabled")?;
        let mut monitor = open_monitor()?;
        let (passive, desktop) = (Clock::default(), Clock::default());
        let active = AtomicBool::new(true);
        let answered = thread::scope(|scope| -> Outcome<Vec<[Instant; 3]>> {
            let reading = scope.spawn(|| read_passively(reader, &passive, &active));
            let typing = scope.spawn(|| {
                let answered = type_keys(keyboard, presses, [&passive, &desktop]);
                active.store(false, Ordering::Release);
                answered
            });
            read_monitor(&mut monitor, &desktop, &active)?;
            reading.join().map_err(|_| "the passive thread failed")??;
            typing.join().map_err(|_| "the typing thread failed")?
        })?;
        monitor.shut().map_err(|error| error.to_string())?;
        print_series(&answered, presses)
    }

    // Say how many presses count, and how long each of the three waits was.
    fn print_series(answered: &[[Instant; 3]], presses: usize) -> Outcome<()> {
        println!("Presses with both cuts: {} of {presses}", answered.len());
        for (name, from, to) in [
            ("Key to passive cut", 0, 1),
            ("Key to monitor cut", 0, 2),
            ("Gain of the passive cut", 1, 2),
        ] {
            let values = answered
                .iter()
                .map(|marks| distance(marks[from], marks[to]));
            println!("{}", report(name, values.collect()));
        }
        if answered.len() < presses {
            return Err("a press without both cuts ended the series".into());
        }
        Ok(())
    }
}

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let presses = std::env::args()
        .nth(1)
        .ok_or("usage: cutoff_gain PRESSES")?;
    linux::measure(presses.parse()?)
}

#[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
fn main() {}
