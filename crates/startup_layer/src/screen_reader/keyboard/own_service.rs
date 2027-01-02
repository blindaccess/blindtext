//! Offers the keyboard interface of GNOME and KDE in the sessions that lack it.
//!
//! It only starts if the user can read the keyboards and write to `uinput`, which the optional
//! udev rule allows. Any failure ends the thread and the kernel returns the keyboards.

use std::env;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant};

use domain::{KeyboardLockState, KeyboardLocks};
use ffi_linux::{Alarm, WaitEpoll};
use infrastructure_input::{ErrorKeyboardSet, KeyChange, KeyboardSet, read_keyboard_locks};
use infrastructure_wayland::{ErrorOwnMonitor, InitialLocks, OwnMonitor, PhysicalKey, Source};
use thiserror::Error;

const BUS: u64 = u64::MAX;
const SEAT: u64 = u64::MAX - 1;
const STOP: u64 = u64::MAX - 2;
const LAYOUT: u64 = u64::MAX - 3;
/// What the monitor listens to, with its token.
const SOURCES: [(Source, u64); 3] = [
    (Source::Bus, BUS),
    (Source::Seat, SEAT),
    (Source::Layout, LAYOUT),
];
const OPENING: Duration = Duration::from_secs(2);
/// The longest time that the reader waits for the service. It also has to look for the keyboards.
const STARTING: Duration = Duration::from_secs(4);
/// Time between attempts to give the compositor its keyboard back.
const WAKING: Duration = Duration::from_millis(200);
/// Time for the first capture. A keyboard in use is captured as soon as its keys are up.
const CAPTURING: Duration = Duration::from_secs(5);
/// Desktops with their own interface, which may appear later than the reader.
const SERVED_DESKTOPS: [&str; 2] = ["GNOME", "KDE"];
pub(in crate::screen_reader) const THREAD: &str = "own_keyboard";

#[derive(Debug, Error)]
enum ErrorOwnKeyboard {
    #[error(transparent)]
    Keyboards(#[from] ErrorKeyboardSet),
    #[error(transparent)]
    Monitor(#[from] ErrorOwnMonitor),
    #[error(transparent)]
    System(#[from] ffi_linux::Errno),
}

/// The running service; dropping it returns the keyboards.
pub(super) struct OwnKeyboard {
    stop: Arc<Alarm>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    /// Until when the first capture may take, and nothing once it was judged.
    deadline: Option<Instant>,
}

impl OwnKeyboard {
    /// Starts the service where it is needed and possible, and waits until it can serve.
    pub(super) fn start(address: &str) -> Option<Self> {
        let desktops = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let has_display = ["WAYLAND_DISPLAY", "DISPLAY"]
            .iter()
            .any(|name| env::var_os(name).is_some());
        if !has_display || is_served(&desktops) {
            return None;
        }
        // A stopped process would keep every keyboard, and nobody could wake it up.
        ffi_linux::ignore_terminal_stops().ok()?;
        let stop = Arc::new(Alarm::new().ok()?);
        let shared = Arc::new(Shared::default());
        let (ready, started) = sync_channel(1);
        let (address, alarm) = (address.to_owned(), Arc::clone(&stop));
        let written = Arc::clone(&shared);
        let thread = Builder::new()
            .name(THREAD.to_owned())
            .spawn(move || {
                // Without the service the reader keeps working, only without its keys.
                let _ = serve(&address, &alarm, &written, &ready);
            })
            .ok()?;
        let mut service = Self {
            stop,
            shared,
            thread: Some(thread),
            deadline: Some(Instant::now() + CAPTURING),
        };
        service.confirm(&started, STARTING).then_some(service)
    }

    /// Waits until the service is ready. One that is late is told to stop and is not waited for.
    fn confirm(&mut self, started: &Receiver<()>, patience: Duration) -> bool {
        let answer = started.recv_timeout(patience);
        if answer == Err(RecvTimeoutError::Timeout) {
            self.thread = None;
        }
        answer.is_ok()
    }

    /// Whether the thread still serves.
    pub(super) fn is_running(&self) -> bool {
        self.thread
            .as_ref()
            .is_some_and(|thread| !thread.is_finished())
    }

    /// The locks that the applications see. The lights of a captured keyboard do not follow them.
    pub(super) fn locks(&self) -> KeyboardLocks {
        self.shared.load()
    }

    /// Tells once that the service runs but could not capture any keyboard.
    pub(super) fn take_without_keyboard(&mut self, now: Instant) -> bool {
        let judged = self.deadline.take_if(|deadline| now >= *deadline).is_some();
        judged && !self.shared.captured.load(Ordering::Acquire)
    }
}

/// What the thread writes: the locks that a command says, and whether it ever had a keyboard.
#[derive(Default)]
struct Shared {
    caps_lock: AtomicBool,
    num_lock: AtomicBool,
    captured: AtomicBool,
}

impl Shared {
    fn store(&self, locks: InitialLocks) {
        self.caps_lock.store(locks.caps_lock, Ordering::Release);
        self.num_lock.store(locks.num_lock, Ordering::Release);
    }

    fn load(&self) -> KeyboardLocks {
        let observed = |lock: &AtomicBool| {
            KeyboardLockState::Unknown.with_observation(Some(lock.load(Ordering::Acquire)))
        };
        KeyboardLocks {
            caps_lock: observed(&self.caps_lock),
            num_lock: observed(&self.num_lock),
            scroll_lock: KeyboardLockState::Unknown,
        }
    }
}

impl Drop for OwnKeyboard {
    fn drop(&mut self) {
        let _ = self.stop.wake();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Whether the compositor offers the interface by itself.
fn is_served(desktops: &str) -> bool {
    desktops
        .split(':')
        .any(|desktop| SERVED_DESKTOPS.contains(&desktop))
}

/// Opens both sides, reports that they are ready and serves until told to stop.
fn serve(
    address: &str,
    stop: &Alarm,
    shared: &Shared,
    ready: &SyncSender<()>,
) -> Result<(), ErrorOwnKeyboard> {
    let epoll = WaitEpoll::new()?;
    let locks = initial_locks(read_keyboard_locks().unwrap_or_default());
    let keyboards = KeyboardSet::open(&epoll)?;
    let mut storage = vec![0; OwnMonitor::STORAGE];
    let monitor = OwnMonitor::open(address, &mut storage, locks, Instant::now() + OPENING)?;
    epoll.add_to_end(stop, STOP, false)?;
    for (source, token) in SOURCES {
        if let Some(descriptor) = monitor.descriptor(source) {
            epoll.add_to_end(descriptor, token, false)?;
        }
    }
    shared.store(monitor.locks());
    let _ = ready.send(());
    move_keys(epoll, keyboards, monitor, shared)
}

/// Moves keys between the keyboards, the reader and the applications.
fn move_keys(
    mut epoll: WaitEpoll,
    mut keyboards: KeyboardSet,
    mut monitor: OwnMonitor<'_>,
    shared: &Shared,
) -> Result<(), ErrorOwnKeyboard> {
    let mut writing = false;
    loop {
        let events = epoll.wait_until_ready(deadline(&keyboards, &monitor))?;
        let expired = events.is_empty();
        for event in events {
            if event.token == STOP {
                return Ok(());
            }
            attend(event.token, &mut keyboards, &mut monitor)?;
        }
        shared.store(monitor.locks());
        recover(&epoll, &mut keyboards, &mut monitor, expired)?;
        if keyboards.has_captured() {
            shared.captured.store(true, Ordering::Release);
        }
        if monitor.has_pending() != writing {
            writing = !writing;
            if let Some(bus) = monitor.descriptor(Source::Bus) {
                epoll.change(bus, BUS, writing)?;
            }
        }
    }
}

/// Captures the keyboards that are waiting and, after a quiet wait, wakes the compositor.
fn recover(
    epoll: &WaitEpoll,
    keyboards: &mut KeyboardSet,
    monitor: &mut OwnMonitor<'_>,
    expired: bool,
) -> Result<(), ErrorOwnKeyboard> {
    if expired && !monitor.has_keyboard() {
        keyboards.wake_compositor()?;
    }
    keyboards.retry(epoll, &mut |change| press(monitor, change))
}

/// Longest wait: the next capture or the next attempt to wake the compositor.
fn deadline(keyboards: &KeyboardSet, monitor: &OwnMonitor<'_>) -> Option<Duration> {
    let waking = (!monitor.has_keyboard()).then_some(WAKING);
    keyboards.deadline().into_iter().chain(waking).min()
}

/// Serves the descriptor that became ready.
fn attend(
    token: u64,
    keyboards: &mut KeyboardSet,
    monitor: &mut OwnMonitor<'_>,
) -> Result<(), ErrorOwnKeyboard> {
    if let Some((source, _)) = SOURCES.into_iter().find(|(_, own)| *own == token) {
        return Ok(monitor.attend(source)?);
    }
    keyboards.attend(token, &mut |change| press(monitor, change))
}

/// Passes one key to the monitor, which says whether the application receives it.
fn press(monitor: &mut OwnMonitor<'_>, change: KeyChange) -> Result<bool, ErrorOwnKeyboard> {
    Ok(monitor.press(PhysicalKey {
        code: change.code,
        pressed: change.pressed,
        repeated: change.repeated,
        time: change.time,
    })?)
}

/// A lock counts as on only if every keyboard agrees.
fn initial_locks(locks: KeyboardLocks) -> InitialLocks {
    InitialLocks {
        caps_lock: locks.caps_lock == KeyboardLockState::On,
        num_lock: locks.num_lock == KeyboardLockState::On,
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn desktops_with_their_own_interface_are_left_alone() {
        for desktops in ["GNOME", "ubuntu:GNOME", "KDE"] {
            assert!(is_served(desktops));
        }
        for desktops in ["", "sway", "Hyprland", "GNOME-Flashback-like"] {
            assert!(!is_served(desktops));
        }
    }

    // The warning comes once, after the time of the first capture, and only without a keyboard.
    #[test]
    fn a_service_without_keyboards_is_told_once() {
        for captured in [false, true] {
            let start = Instant::now();
            let mut service = OwnKeyboard {
                stop: Arc::new(Alarm::new().expect("an alarm")),
                shared: Arc::new(Shared::default()),
                thread: None,
                deadline: Some(start + CAPTURING),
            };
            service.shared.captured.store(captured, Ordering::Release);
            assert!(!service.take_without_keyboard(start));
            assert_eq!(service.take_without_keyboard(start + CAPTURING), !captured);
            assert!(!service.take_without_keyboard(start + 2 * CAPTURING));
        }
    }

    // A service that is late is told to stop, and nobody waits for its thread.
    #[test]
    fn a_late_service_does_not_hold_the_reader() {
        for is_late in [false, true] {
            let stop = Arc::new(Alarm::new().expect("an alarm"));
            let (ready, started) = sync_channel(1);
            let (finish, held) = sync_channel::<()>(1);
            let thread = std::thread::spawn(move || {
                if !is_late {
                    let _ = ready.send(());
                }
                let _ = held.recv();
                drop(ready);
            });
            let mut service = OwnKeyboard {
                stop: Arc::clone(&stop),
                shared: Arc::new(Shared::default()),
                thread: Some(thread),
                deadline: None,
            };
            let is_ready = service.confirm(&started, Duration::from_millis(50));
            assert_eq!(is_ready, !is_late);
            assert_eq!(service.thread.is_some(), !is_late);
            if is_ready {
                finish.send(()).expect("the thread waits");
            }
            drop(service);
            let reading = ffi_linux::InterestSocket::Reading;
            assert!(ffi_linux::wait_socket(&*stop, reading, Instant::now()).is_ok());
            let _ = finish.try_send(());
        }
    }

    #[test]
    fn an_uncertain_lock_starts_off() {
        let locks = initial_locks(KeyboardLocks {
            caps_lock: KeyboardLockState::Conflicting,
            num_lock: KeyboardLockState::On,
            scroll_lock: KeyboardLockState::Unknown,
        });
        assert!(!locks.caps_lock && locks.num_lock);
    }
}
