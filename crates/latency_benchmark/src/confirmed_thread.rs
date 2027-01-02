//! A thread that has to be ready before the measurement begins.

use std::io;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

/// Starts a thread that prepares itself and then takes turns while they give `true`. It returns once the
/// first turn is over, or with why the thread could not prepare itself.
///
/// # Errors
/// The thread cannot be created, or its preparation fails.
pub fn spawn_confirmed(
    name: &str,
    prepare: impl FnOnce() -> Result<(), String> + Send + 'static,
    mut turn: impl FnMut() -> bool + Send + 'static,
) -> io::Result<JoinHandle<()>> {
    let (ready, confirmation) = mpsc::channel();
    let thread = thread::Builder::new().name(name.into()).spawn(move || {
        let prepared = prepare();
        // a thread that is ready but has not run yet is no company for what is measured
        let mut goes_on = prepared.is_ok() && turn();
        // the caller waits for this answer, so it is always there to take it
        let _ = ready.send(prepared);
        while goes_on {
            goes_on = turn();
        }
    })?;
    let prepared = confirmation
        .recv()
        .map_err(|_| io::Error::other("the thread ended before it was ready"))?;
    prepared.map_err(io::Error::other)?;
    Ok(thread)
}

#[cfg(test)]
mod test_suite {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Arc, mpsc};
    use std::thread;
    use std::time::Duration;

    use super::spawn_confirmed;

    // While the thread is held before it is ready, the caller does not go on to measure.
    #[test]
    fn the_caller_waits_for_the_preparation() {
        let (release, held) = mpsc::channel::<()>();
        let (began, beginning) = mpsc::channel();
        let (returned, result) = mpsc::channel();
        thread::spawn(move || {
            let prepare = move || {
                let _ = began.send(());
                held.recv().map_err(|error| error.to_string())
            };
            let _ = returned.send(spawn_confirmed("held", prepare, || false).is_ok());
        });
        // the time counts since the preparation began, however late that thread was
        assert_eq!(beginning.recv_timeout(Duration::from_secs(30)), Ok(()));
        assert!(result.recv_timeout(Duration::from_millis(200)).is_err());
        assert!(release.send(()).is_ok());
        assert_eq!(result.recv_timeout(Duration::from_secs(30)), Ok(true));
    }

    // A thread that is held between its preparation and its first turn is not running yet.
    #[test]
    fn the_caller_waits_for_the_first_turn() {
        let (release, held) = mpsc::channel::<()>();
        let (began, beginning) = mpsc::channel();
        let (returned, result) = mpsc::channel();
        let (ended, end) = mpsc::channel();
        let taken = Arc::new(AtomicU32::new(0));
        let counted = Arc::clone(&taken);
        thread::spawn(move || {
            let turn = move || {
                if counted.load(Ordering::Acquire) == 0 {
                    let _ = began.send(());
                    let _ = held.recv();
                }
                counted.fetch_add(1, Ordering::AcqRel) < 2
            };
            let started = spawn_confirmed("held", || Ok(()), turn);
            let _ = returned.send(started.is_ok());
            // the three turns end by themselves
            let _ = ended.send(started.is_ok_and(|thread| thread.join().is_ok()));
        });
        assert_eq!(beginning.recv_timeout(Duration::from_secs(30)), Ok(()));
        assert!(result.recv_timeout(Duration::from_millis(200)).is_err());
        assert!(release.send(()).is_ok());
        for told in [result, end] {
            assert_eq!(told.recv_timeout(Duration::from_secs(30)), Ok(true));
        }
        // a thread that ended after its first turn would leave the processor free
        assert_eq!(taken.load(Ordering::Acquire), 3);
    }

    #[test]
    fn a_failed_preparation_is_told_and_nothing_runs() {
        let (ran, run) = mpsc::channel();
        let started = spawn_confirmed(
            "failed",
            || Err("no affinity".into()),
            move || {
                let _ = ran.send(());
                false
            },
        );
        assert!(started.is_err());
        assert!(run.recv().is_err());
    }
}
