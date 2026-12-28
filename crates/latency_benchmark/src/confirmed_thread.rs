//! A thread that has to be ready before the measurement begins.

use std::io;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

/// Starts a thread and returns once it has prepared itself, or with why it could not.
///
/// # Errors
/// The thread cannot be created, or its preparation fails.
pub fn spawn_confirmed(
    name: &str,
    prepare: impl FnOnce() -> Result<(), String> + Send + 'static,
    run: impl FnOnce() + Send + 'static,
) -> io::Result<JoinHandle<()>> {
    let (ready, confirmation) = mpsc::channel();
    let thread = thread::Builder::new().name(name.into()).spawn(move || {
        let prepared = prepare();
        let is_ready = prepared.is_ok();
        // the caller waits for this answer, so it is always there to take it
        let _ = ready.send(prepared);
        if is_ready {
            run();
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
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use super::spawn_confirmed;

    // While the thread is held before it is ready, the caller does not go on to measure.
    #[test]
    fn the_caller_waits_for_the_preparation() {
        let (release, held) = mpsc::channel::<()>();
        let (returned, result) = mpsc::channel();
        thread::spawn(move || {
            let prepare = move || held.recv().map_err(|error| error.to_string());
            let _ = returned.send(spawn_confirmed("held", prepare, || ()).is_ok());
        });
        assert!(result.recv_timeout(Duration::from_millis(200)).is_err());
        assert!(release.send(()).is_ok());
        assert_eq!(result.recv_timeout(Duration::from_secs(30)), Ok(true));
    }

    #[test]
    fn a_failed_preparation_is_told_and_nothing_runs() {
        let (ran, run) = mpsc::channel();
        let started = spawn_confirmed(
            "failed",
            || Err("no affinity".into()),
            move || {
                let _ = ran.send(());
            },
        );
        assert!(started.is_err());
        assert!(run.recv().is_err());
    }
}
