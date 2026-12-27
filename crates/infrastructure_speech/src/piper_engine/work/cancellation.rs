//! A parked monitor asks ONNX to finish the obsolete inference.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::thread::{self, Thread};

use concurrency::{CounterGeneration, MarkGeneration};
use ffi_onnxruntime::CancellationOnnx;

use super::Order;
use crate::piper_engine::control::Cancellers;

/// The generations of real orders and of phrases in advance.
#[derive(Clone, Copy)]
pub(super) struct Generations<'a> {
    pub(super) orders: &'a CounterGeneration,
    pub(super) hints: &'a CounterGeneration,
}

/// The inference in progress and what makes it obsolete.
struct Active<'api> {
    mark: MarkGeneration,
    silent: bool,
    control: CancellationOnnx<'api>,
}

impl Active<'_> {
    // A phrase in advance follows its own generation.
    fn is_obsolete(&self, generations: Generations<'_>) -> bool {
        let counter = if self.silent {
            generations.hints
        } else {
            generations.orders
        };
        !counter.is_current_item(self.mark)
    }
}

pub(super) struct Monitor<'api> {
    active: Mutex<Option<Active<'api>>>,
    completed_record: AtomicBool,
    pub(super) threadlet: OnceLock<Thread>,
}

impl<'api> Monitor<'api> {
    pub(super) fn new_item() -> Self {
        Self {
            active: Mutex::new(None),
            completed_record: AtomicBool::new(false),
            threadlet: OnceLock::new(),
        }
    }

    fn active(&self) -> MutexGuard<'_, Option<Active<'api>>> {
        self.active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn register_entry(
        &self,
        order: &Order,
        control: CancellationOnnx<'api>,
    ) -> Record<'_, 'api> {
        *self.active() = Some(Active {
            mark: order.mark,
            silent: order.silent,
            control,
        });
        self.wake();
        Record { monitor: self }
    }

    pub(super) fn wake(&self) {
        if let Some(threadlet) = self.threadlet.get() {
            threadlet.unpark();
        }
    }

    pub(super) fn watch(&self, generations: Generations<'_>) {
        loop {
            if self.completed_record.load(Ordering::Acquire) {
                return;
            }
            let control_command = {
                let mut active = self.active();
                active
                    .take_if(|active| active.is_obsolete(generations))
                    .map(|active| active.control)
            };
            if let Some(mut control_command) = control_command {
                let _ = control_command.cancel();
            }
            thread::park();
        }
    }

    pub(super) fn shut(&self) {
        self.completed_record.store(true, Ordering::Release);
        self.wake();
    }
}

pub(super) struct Record<'monitor, 'api> {
    monitor: &'monitor Monitor<'api>,
}

impl Drop for Record<'_, '_> {
    fn drop(&mut self) {
        *self.monitor.active() = None;
    }
}

pub(super) struct ShutdownEvent<'a, 'api>(pub(super) &'a Monitor<'api>);

impl Drop for ShutdownEvent<'_, '_> {
    fn drop(&mut self) {
        self.0.shut();
    }
}

/// Launches the monitor before announcing that the worker is ready.
pub(super) fn launch<'scope>(
    context_extent: &'scope thread::Scope<'scope, '_>,
    monitor: &'scope Monitor<'_>,
    generations: Generations<'scope>,
    destination: &Cancellers,
) -> Result<(), std::io::Error> {
    let threadlet = thread::Builder::new()
        .name("cancelador_piper".to_owned())
        .spawn_scoped(context_extent, move || monitor.watch(generations))?;
    let _ = monitor.threadlet.set(threadlet.thread().clone());
    destination.add(threadlet.thread().clone());
    Ok(())
}
