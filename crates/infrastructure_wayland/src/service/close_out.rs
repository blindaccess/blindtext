//! Worker shutdown and release of captures from the control thread.

use std::any::Any;
use std::io;
use std::marker::PhantomData;
use std::os::unix::net::UnixStream;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Weak};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use application_layer::CutoffImmediate;
use infrastructure_dbus::ErrorLoop;
use thiserror::Error;

use super::{DetailEndInput, ReasonEndInput, Resources, Return, Shared};
use crate::monitor::close_socket;
use crate::{ErrorMonitorKeyboard, ErrorShutdownMonitor, EventWithCutoff};

const TIMEOUT_STOP: Duration = Duration::from_millis(300);

#[derive(Debug, Error)]
pub enum ErrorThreadInput {
    #[error("entrada.hilo_caido_fuera_de_barrera")]
    WithoutResources,
    #[error("entrada.plazo_cierre_teclado")]
    Deadline {
        #[source]
        close_out: Option<ErrorShutdownMonitor>,
        gathering: Option<io::Error>,
    },
}

/// Delivered after closing and joining Monitor in control; the controls return to their owner.
pub struct EndServiceInput<V: CutoffImmediate, A: CutoffImmediate> {
    pub reason_code: ReasonEndInput,
    pub voice: V,
    pub audio: A,
    pub detail: Option<DetailEndInput>,
    pub event_no_published: Option<EventWithCutoff<V::Error, A::Error>>,
    pub request_shutdown: (Option<ErrorShutdownMonitor>, Option<ErrorLoop>),
    pub error_shutdown: Option<ErrorMonitorKeyboard>,
    pub error_notice_final: Option<io::Error>,
    pub crash: Option<Box<dyn Any + Send>>,
}

/// Control owner, !Send/!Sync: Drop may wait and close; never use it from input or audio.
///
/// ```
/// struct Control;
/// impl application_layer::CutoffImmediate for Control {
///     type Error = ();
///     fn cut_off(&self) -> Result<(), ()> { Ok(()) }
/// }
/// fn require<T>() {}
/// require::<infrastructure_wayland::ThreadInput<Control, Control>>();
/// ```
///
/// ```compile_fail,E0277
/// struct Control;
/// impl application_layer::CutoffImmediate for Control {
///     type Error = ();
///     fn cut_off(&self) -> Result<(), ()> { Ok(()) }
/// }
/// fn require<T: Send>() {}
/// require::<infrastructure_wayland::ThreadInput<Control, Control>>();
/// ```
///
/// ```compile_fail,E0277
/// struct Control;
/// impl application_layer::CutoffImmediate for Control {
///     type Error = ();
///     fn cut_off(&self) -> Result<(), ()> { Ok(()) }
/// }
/// fn require<T: Sync>() {}
/// require::<infrastructure_wayland::ThreadInput<Control, Control>>();
/// ```
pub struct ThreadInput<V: CutoffImmediate, A: CutoffImmediate> {
    threadlet: Option<JoinHandle<Return<V, A>>>,
    shared_value: Arc<Shared>,
    connection: Weak<UnixStream>,
    end_point: Receiver<()>,
    gather: fn(JoinHandle<Return<V, A>>) -> io::Result<()>,
    _only_control: PhantomData<Rc<()>>,
}

impl<V: CutoffImmediate, A: CutoffImmediate> ThreadInput<V, A> {
    pub(super) fn new_item(
        threadlet: JoinHandle<Return<V, A>>,
        shared_value: Arc<Shared>,
        connection: Weak<UnixStream>,
        end_point: Receiver<()>,
    ) -> Self
    where
        V: Send + 'static,
        A: Send + 'static,
        V::Error: Send + 'static,
        A::Error: Send + 'static,
    {
        Self {
            threadlet: Some(threadlet),
            shared_value,
            connection,
            end_point,
            gather: collect_outside_of_input,
            _only_control: PhantomData,
        }
    }

    /// # Errors
    /// Error waking the worker; the atomic request remains published.
    pub fn request_stop(&self) -> io::Result<()> {
        self.shared_value.halt()
    }

    #[must_use]
    pub fn completed_record(&self) -> bool {
        self.threadlet.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Joins and closes in control. After requesting stop, bounds the wait for the worker.
    /// # Errors
    /// The stop deadline expired or the worker could not return its resources.
    pub fn wait_until_ready(mut self) -> Result<EndServiceInput<V, A>, ErrorThreadInput> {
        self.combine()
    }

    fn combine(&mut self) -> Result<EndServiceInput<V, A>, ErrorThreadInput> {
        let threadlet = self
            .threadlet
            .take()
            .ok_or(ErrorThreadInput::WithoutResources)?;
        if self.shared_value.stoppage.load(Ordering::Acquire)
            && !threadlet.is_finished()
            && self.end_point.recv_timeout(TIMEOUT_STOP) == Err(RecvTimeoutError::Timeout)
        {
            let close_out = close_socket(&self.connection);
            let gathering = (self.gather)(threadlet).err();
            return Err(ErrorThreadInput::Deadline {
                close_out,
                gathering,
            });
        }
        let return_code = threadlet
            .join()
            .map_err(|_| ErrorThreadInput::WithoutResources)?;
        Ok(close_in_control(return_code))
    }
}

impl<V: CutoffImmediate, A: CutoffImmediate> Drop for ThreadInput<V, A> {
    fn drop(&mut self) {
        if self.threadlet.is_some() {
            let _ = self.request_stop();
            let _ = self.combine();
        }
    }
}

// Only the exceptional shutdown needs another thread to receive the resources without blocking
// control.
fn collect_outside_of_input<V, A>(threadlet: JoinHandle<Return<V, A>>) -> io::Result<()>
where
    V: CutoffImmediate + Send + 'static,
    A: CutoffImmediate + Send + 'static,
    V::Error: Send + 'static,
    A::Error: Send + 'static,
{
    thread::Builder::new()
        .name("recoger_entrada".to_owned())
        .spawn(move || {
            if let Ok(return_code) = threadlet.join() {
                drop(close_in_control(return_code));
            }
        })
        .map(drop)
}

fn close_in_control<V: CutoffImmediate, A: CutoffImmediate>(
    return_code: Return<V, A>,
) -> EndServiceInput<V, A> {
    let Resources {
        monitor,
        voice,
        audio,
        output_result,
        ..
    } = return_code.resources;
    let error_shutdown = monitor.shut().err();
    // The producer and its pending items are also destroyed in control, not during the input
    // unwind.
    drop(output_result);
    EndServiceInput {
        reason_code: return_code.end_point.reason_code,
        voice,
        audio,
        detail: return_code.end_point.detail,
        event_no_published: return_code.end_point.no_published,
        request_shutdown: return_code.request_shutdown,
        error_shutdown,
        error_notice_final: return_code.error_notice_final,
        crash: return_code.crash,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use std::io::Read as _;
    use std::sync::mpsc::sync_channel;
    use std::time::Instant;

    use super::*;

    struct Cutoff;

    impl CutoffImmediate for Cutoff {
        type Error = ();

        fn cut_off(&self) -> Result<(), ()> {
            Ok(())
        }
    }

    #[test]
    fn worker_interrupts_socket_when_monitor_is_not_returned() {
        for consume in [true, false] {
            check_shutdown(consume);
        }
    }

    fn check_shutdown(consume: bool) {
        let (socket, mut other_extreme) = UnixStream::pair().unwrap();
        let socket = Arc::new(socket);
        other_extreme
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let shared_value = Arc::new(Shared::new_item().unwrap());
        let (notice_end, end_point) = sync_channel(0);
        let (keep_going, pause) = sync_channel(1);
        let worker = thread::spawn(move || -> Return<Cutoff, Cutoff> {
            let _notice_end = notice_end;
            let _ = pause.recv_timeout(Duration::from_secs(4));
            panic!("trabajador de ensayo sin recursos");
        });
        let input_entry =
            ThreadInput::new_item(worker, shared_value, Arc::downgrade(&socket), end_point);
        let startup_state = Instant::now();
        if consume {
            input_entry.request_stop().unwrap();
            assert!(matches!(
                input_entry.wait_until_ready(),
                Err(ErrorThreadInput::Deadline {
                    close_out: None,
                    gathering: None
                })
            ));
        } else {
            drop(input_entry);
        }
        assert!(startup_state.elapsed() < Duration::from_secs(3));
        assert_eq!(other_extreme.read(&mut [0]).unwrap(), 0);
        keep_going.send(()).unwrap();
    }
}
