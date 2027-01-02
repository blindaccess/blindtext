//! Termination signals received on the owning thread, without asynchronous handlers.

use std::cell::Cell;
use std::io;
use std::marker::PhantomData;
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, BorrowedFd, FromRawFd, OwnedFd};
use std::rc::Rc;

/// Termination signals this guard can receive.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SignalTermination {
    Hup,
    Int,
    Quit,
    Term,
}

/// Blocks the four signals on the current thread and receives them via signalfd.
///
/// Install before starting other threads: these inherit the mask. The caller must ensure that no
/// earlier thread can receive these signals. It does not change inherited ignored dispositions. It
/// does not intercept SIGKILL nor synchronous faults. It must destroy the captured resources before
/// destroying this guard. A pending signal may act when the mask is restored; it is not discarded.
/// The guard cannot be transferred to another thread nor shared between threads. Only one guard of
/// this type is allowed per thread. While it is active, the caller must not modify the mask with
/// other handlers nor create foreign signal guards that restore it. It does not control existing
/// threads.
///
/// ```
/// fn require<T>() {}
/// require::<ffi_linux::SignalsTermination>();
/// ```
/// ```compile_fail,E0277
/// fn require<T: Send>() {}
/// require::<ffi_linux::SignalsTermination>();
/// ```
/// ```compile_fail,E0277
/// fn require<T: Sync>() {}
/// require::<ffi_linux::SignalsTermination>();
/// ```
pub struct SignalsTermination {
    descriptor: OwnedFd,
    mask_previous: libc::sigset_t,
    restored_state: bool,
    _thread: PhantomData<Rc<()>>,
}

impl SignalsTermination {
    /// Blocks the signals before creating the descriptor. On failure restores the original mask; if
    /// that restoration fails, that error is returned.
    ///
    /// # Errors
    /// Returns the mask or signalfd creation errors, or `AlreadyExists` if a guard is already
    /// active on this thread.
    pub fn install_project() -> io::Result<Self> {
        install_with(create_descriptor)
    }

    /// Consumes an available signal, or returns `None` if there is none.
    ///
    /// # Errors
    /// Returns read errors, interruptions and incomplete records.
    pub fn receive(&self) -> io::Result<Option<SignalTermination>> {
        let mut data_record = MaybeUninit::<libc::signalfd_siginfo>::uninit();
        let extent = std::mem::size_of::<libc::signalfd_siginfo>();
        // SAFETY: data_record points to writable memory of size extent; fd remains open.
        let read_values = unsafe {
            libc::read(
                self.descriptor.as_raw_fd(),
                data_record.as_mut_ptr().cast(),
                extent,
            )
        };
        if read_values < 0 {
            let error = io::Error::last_os_error();
            return if error.kind() == io::ErrorKind::WouldBlock {
                Ok(None)
            } else {
                Err(error)
            };
        }
        if usize::try_from(read_values).ok() != Some(extent) {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "signalfd incompleto",
            ));
        }
        // SAFETY: read initialized exactly the complete record.
        let number = i32::try_from(unsafe { data_record.assume_init() }.ssi_signo)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "señal inesperada"))?;
        let event_signal = match number {
            libc::SIGHUP => SignalTermination::Hup,
            libc::SIGINT => SignalTermination::Int,
            libc::SIGQUIT => SignalTermination::Quit,
            libc::SIGTERM => SignalTermination::Term,
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "señal inesperada",
                ));
            }
        };
        Ok(Some(event_signal))
    }

    /// Restores the previous mask. With pending signals it may not return.
    ///
    /// # Errors
    /// Returns the error of `pthread_sigmask`, and Drop tries again.
    pub fn restore(mut self) -> io::Result<()> {
        restore(&self.mask_previous)?;
        self.restored_state = true;
        Ok(())
    }
}

use std::os::fd::AsRawFd;

impl AsFd for SignalsTermination {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.descriptor.as_fd()
    }
}

impl Drop for SignalsTermination {
    fn drop(&mut self) {
        if !self.restored_state {
            let _ = restore(&self.mask_previous);
        }
        let _ = INSTALLED.try_with(|current_status| current_status.set(false));
    }
}

const TERMINATION: [i32; 4] = [libc::SIGHUP, libc::SIGINT, libc::SIGQUIT, libc::SIGTERM];

thread_local! {
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
}

fn install_with(
    make: impl FnOnce(&libc::sigset_t) -> io::Result<OwnedFd>,
) -> io::Result<SignalsTermination> {
    let occupied = INSTALLED.with(|current_status| current_status.replace(true));
    if occupied {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "guardia ya instalada",
        ));
    }
    let outcome = install_blocked(make);
    if outcome.is_err() {
        INSTALLED.with(|current_status| current_status.set(false));
    }
    outcome
}

fn install_blocked(
    make: impl FnOnce(&libc::sigset_t) -> io::Result<OwnedFd>,
) -> io::Result<SignalsTermination> {
    let mask = mask_termination()?;
    // libc may write only the kernel bits: also initialize the rest of the Rust type.
    let mut previous = MaybeUninit::<libc::sigset_t>::zeroed();
    // SAFETY: both pointers are valid, and pthread_sigmask initializes the previous mask on
    // success.
    let source_code =
        unsafe { libc::pthread_sigmask(libc::SIG_BLOCK, &raw const mask, previous.as_mut_ptr()) };
    check_code(source_code)?;
    // SAFETY: pthread_sigmask initialized the previous mask.
    let previous = unsafe { previous.assume_init() };
    let descriptor = match make(&mask) {
        Ok(descriptor) => descriptor,
        Err(error) => {
            restore(&previous)?;
            return Err(error);
        }
    };
    Ok(SignalsTermination {
        descriptor,
        mask_previous: previous,
        restored_state: false,
        _thread: PhantomData,
    })
}

fn create_descriptor(mask: &libc::sigset_t) -> io::Result<OwnedFd> {
    // SAFETY: the mask is initialized and the flags are valid for signalfd.
    let fd = unsafe { libc::signalfd(-1, mask, libc::SFD_CLOEXEC | libc::SFD_NONBLOCK) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: signalfd returned a new descriptor with exclusive ownership.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn mask_termination() -> io::Result<libc::sigset_t> {
    let mut mask = MaybeUninit::<libc::sigset_t>::zeroed();
    // SAFETY: sigemptyset initializes the memory pointed to if it returns zero.
    if unsafe { libc::sigemptyset(mask.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: sigemptyset initialized the mask.
    let mut mask = unsafe { mask.assume_init() };
    for event_signal in TERMINATION {
        // SAFETY: mask initialized and signal valid for sigaddset.
        if unsafe { libc::sigaddset(&raw mut mask, event_signal) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(mask)
}

/// Tells whether one of the termination signals waits for its guard, without taking it.
///
/// # Errors
/// The system does not tell the signals that wait.
pub fn is_termination_pending() -> io::Result<bool> {
    let mut pending = MaybeUninit::<libc::sigset_t>::zeroed();
    // SAFETY: sigpending writes the set to valid memory, which was also initialized to zero.
    if unsafe { libc::sigpending(pending.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: sigpending initialized the set.
    let pending = unsafe { pending.assume_init() };
    Ok(TERMINATION
        .into_iter()
        // SAFETY: the set is initialized and the signal is valid.
        .any(|signal| unsafe { libc::sigismember(&raw const pending, signal) } == 1))
}

/// Keeps this process running when a terminal asks it to stop.
///
/// # Errors
/// The system did not accept the change of a signal.
pub fn ignore_terminal_stops() -> io::Result<()> {
    for event_signal in [libc::SIGTSTP, libc::SIGTTIN, libc::SIGTTOU] {
        // SAFETY: SIG_IGN is a valid action for these signals and installs no handler.
        if unsafe { libc::signal(event_signal, libc::SIG_IGN) } == libc::SIG_ERR {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

fn restore(mask: &libc::sigset_t) -> io::Result<()> {
    // SAFETY: the mask is initialized and the null third argument is valid.
    check_code(unsafe { libc::pthread_sigmask(libc::SIG_SETMASK, mask, std::ptr::null_mut()) })
}

fn check_code(source_code: i32) -> io::Result<()> {
    if source_code == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(source_code))
    }
}

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)] // A failure of the setup has to fail the test.
    use super::*;

    fn includes(event_signal: i32) -> bool {
        let mut blocked = MaybeUninit::<libc::sigset_t>::zeroed();
        // SAFETY: the output pointer is valid; querying does not change the mask.
        let source_code = unsafe {
            libc::pthread_sigmask(libc::SIG_SETMASK, std::ptr::null(), blocked.as_mut_ptr())
        };
        assert_eq!(source_code, 0);
        // SAFETY: pthread_sigmask initialized the mask and sigismember queries it.
        let blocked = unsafe { blocked.assume_init() };
        // SAFETY: the mask is initialized and the signal is valid.
        unsafe { libc::sigismember(&raw const blocked, event_signal) == 1 }
    }

    fn check_attributes_descriptor(guard: &SignalsTermination) {
        let descriptor = guard.as_fd().as_raw_fd();
        // SAFETY: the descriptor is open and the commands query its attributes.
        let close_out = unsafe { libc::fcntl(descriptor, libc::F_GETFD) };
        // SAFETY: the descriptor is open and the command only queries its attributes.
        let current_status = unsafe { libc::fcntl(descriptor, libc::F_GETFL) };
        assert_ne!(close_out, -1);
        assert_ne!(current_status, -1);
        assert_ne!(close_out & libc::FD_CLOEXEC, 0);
        assert_ne!(current_status & libc::O_NONBLOCK, 0);
    }

    // Whoever sleeps on purpose can look for a signal, which its guard still receives afterwards.
    #[test]
    fn a_signal_that_waits_is_seen_and_not_taken() {
        let guard = SignalsTermination::install_project().unwrap();
        assert!(!is_termination_pending().unwrap());
        // SAFETY: SIGTERM is blocked on this thread.
        assert_eq!(unsafe { libc::raise(libc::SIGTERM) }, 0);
        assert!(is_termination_pending().unwrap() && is_termination_pending().unwrap());
        assert_eq!(guard.receive().unwrap(), Some(SignalTermination::Term));
        assert!(!is_termination_pending().unwrap());
        guard.restore().unwrap();
    }

    #[test]
    fn preserves_pending_signal_when_previous_mask_blocked_it() {
        let mask = mask_termination().unwrap();
        let mut prior_entry = MaybeUninit::<libc::sigset_t>::zeroed();
        // SAFETY: the masks are valid and the output is initialized when zero is returned.
        let source_code = unsafe {
            libc::pthread_sigmask(libc::SIG_BLOCK, &raw const mask, prior_entry.as_mut_ptr())
        };
        assert_eq!(source_code, 0);
        // SAFETY: pthread_sigmask initialized the previous mask.
        let prior_entry = unsafe { prior_entry.assume_init() };
        let guard = SignalsTermination::install_project().unwrap();
        // SAFETY: SIGTERM is blocked on this thread.
        assert_eq!(unsafe { libc::raise(libc::SIGTERM) }, 0);
        drop(guard);
        assert!(includes(libc::SIGTERM));
        let guard = SignalsTermination::install_project().unwrap();
        assert_eq!(guard.receive().unwrap(), Some(SignalTermination::Term));
        guard.restore().unwrap();
        restore(&prior_entry).unwrap();
    }

    #[test]
    fn restores_previous_mask_and_rolls_back_failure() {
        let before = [libc::SIGHUP, libc::SIGINT, libc::SIGQUIT, libc::SIGTERM].map(includes);
        let outcome = install_with(|_| Err(io::Error::from_raw_os_error(libc::EMFILE)));
        assert_eq!(outcome.err().unwrap().raw_os_error(), Some(libc::EMFILE));
        assert_eq!(
            before,
            [libc::SIGHUP, libc::SIGINT, libc::SIGQUIT, libc::SIGTERM].map(includes)
        );
        let guard = SignalsTermination::install_project().unwrap();
        assert!(
            matches!(SignalsTermination::install_project(), Err(error) if error.kind() == io::ErrorKind::AlreadyExists)
        );
        assert!(
            [libc::SIGHUP, libc::SIGINT, libc::SIGQUIT, libc::SIGTERM]
                .into_iter()
                .all(includes)
        );
        assert_eq!(guard.receive().unwrap(), None);
        check_attributes_descriptor(&guard);
        // SAFETY: raise directs SIGTERM to the current thread, where the guard blocks it.
        assert_eq!(unsafe { libc::raise(libc::SIGTERM) }, 0);
        assert_eq!(guard.receive().unwrap(), Some(SignalTermination::Term));
        guard.restore().unwrap();
        assert_eq!(
            before,
            [libc::SIGHUP, libc::SIGINT, libc::SIGQUIT, libc::SIGTERM].map(includes)
        );
    }
}
