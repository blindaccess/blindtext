//! Raises the threads between a key or an event and its speech above ordinary programs.

use std::fs;
use std::io::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use ffi_linux::{is_normal_policy, limit_real_time, request_portion_of};
use infrastructure_wayland::thread_priority::{PriorityBroker, ThreadRequest, raise_threads};
use messages::language::SessionLanguage;
use messages::speak_focus::notice_priority_unavailable;
use reader_loop::surroundings::WorkerPriority;

/// Workers that produce speech or feed ALSA.
const SPEECH_THREADS: [&str; 3] = ["hilo_voz", "hilo_piper", "blindtext-alsa"];
/// `PipeWire` names its callback thread like this in every client.
const AUDIO_THREAD: &str = "data-loop.0";
/// Longest uninterrupted real-time run that `RealtimeKit` accepts by default.
const REAL_TIME_BUDGET: Duration = Duration::from_millis(200);
const WAKING_THREADS: [&str; 3] = ["hilo_bus", "hilo_entrada", super::keyboard::OWN_THREAD];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Task {
    Core,
    Speech,
    Audio,
    Waking,
}

// The core runs on the main thread. The others carry their creation name.
fn classify(process: u32, thread: u32, name: &str) -> Option<Task> {
    if thread == process {
        Some(Task::Core)
    } else if SPEECH_THREADS.contains(&name) {
        Some(Task::Speech)
    } else if name == AUDIO_THREAD {
        Some(Task::Audio)
    } else {
        WAKING_THREADS.contains(&name).then_some(Task::Waking)
    }
}

// List the threads of this process that have one of these tasks.
fn reader_threads(wanted: &[Task]) -> Vec<u32> {
    let process = std::process::id();
    let Ok(entries) = fs::read_dir("/proc/self/task") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let thread = entry.file_name().to_str()?.parse().ok()?;
            let name = fs::read_to_string(entry.path().join("comm")).ok()?;
            let task = classify(process, thread, name.trim_end())?;
            wanted.contains(&task).then_some(thread)
        })
        .collect()
}

// PipeWire 1.4 was seen to report real time while its request never reached `RealtimeKit`.
fn audio_threads_without_real_time() -> Vec<(u32, ThreadRequest)> {
    // The service refuses a process without this limit and reports it in its reply.
    let _ = limit_real_time(REAL_TIME_BUDGET);
    reader_threads(&[Task::Audio])
        .into_iter()
        .filter(|thread| is_normal_policy(*thread))
        .map(|thread| (thread, ThreadRequest::RealTime))
        .collect()
}

/// What a request needs to be repeated later, and its result for the audio.
pub(super) struct ThreadPriority {
    slice_us: u64,
    language: SessionLanguage,
    audio_denied: Arc<AtomicBool>,
}

impl ThreadPriority {
    /// Raises the threads that exist now and keeps what later requests need.
    #[must_use]
    pub(super) fn start(slice_us: u64, language: SessionLanguage) -> Self {
        let priority = Self {
            slice_us,
            language,
            audio_denied: Arc::default(),
        };
        priority.raise();
        priority
    }

    /// Requests the priority on a helper thread, so the reader never waits for the service.
    ///
    /// `RealtimeKit` grants a few threads to each user and the audio server needs some of them.
    /// The workers that wake the core keep their short CPU slice instead.
    fn raise(&self) {
        let language = self.language;
        let audio_denied = Arc::clone(&self.audio_denied);
        let spawned = thread::Builder::new()
            .name("blindtext-nice".into())
            .spawn(move || {
                let mut threads: Vec<_> = reader_threads(&[Task::Core, Task::Speech])
                    .into_iter()
                    .map(|thread| (thread, ThreadRequest::HighPriority))
                    .collect();
                threads.extend(audio_threads_without_real_time());
                if let Err(error) = raise_threads(PriorityBroker::detect(), &threads) {
                    let notice = notice_priority_unavailable(language);
                    let _ = writeln!(std::io::stderr(), "{notice} {error}");
                }
                let denied = !audio_threads_without_real_time().is_empty();
                audio_denied.store(denied, Ordering::Release);
            });
        drop(spawned);
    }
}

impl WorkerPriority for ThreadPriority {
    // Tells once that the audio callback stayed without real time after the request.
    fn take_audio_denied(&self) -> bool {
        self.audio_denied.load(Ordering::Acquire) && self.audio_denied.swap(false, Ordering::AcqRel)
    }

    // Restores the short CPU slice of the workers opened after the core was raised.
    //
    // The kernel resets it in every thread that a raised one creates.
    fn restore_slices(&self) {
        if self.slice_us == 0 {
            return;
        }
        for thread in reader_threads(&[Task::Waking]) {
            // A kernel without custom slices keeps its own.
            let _ = request_portion_of(thread, Duration::from_micros(self.slice_us));
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::{Task, classify};

    #[test]
    fn selects_only_the_threads_that_lead_to_speech() {
        assert_eq!(classify(10, 10, "blindtext"), Some(Task::Core));
        assert_eq!(classify(10, 11, "hilo_voz"), Some(Task::Speech));
        assert_eq!(classify(10, 12, "hilo_entrada"), Some(Task::Waking));
        assert_eq!(classify(10, 13, "data-loop.0"), Some(Task::Audio));
        assert_eq!(classify(10, 14, "blindtext-route"), None);
    }
}
