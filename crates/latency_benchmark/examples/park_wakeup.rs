//! Measures how long a thread asleep in `park_timeout` takes to return when another thread calls
//! `unpark` on it: the wake-up of the loop without kernel polling (f11.029).
//!
//! The waker thread takes the monotonic time (`Instant`, which on Linux is `CLOCK_MONOTONIC`) right
//! before calling `unpark`; the sleeping thread takes the time on returning from `park_timeout`.
//! The difference includes the `unpark` call and the context switch. Between repetitions the waker
//! waits a random pause (by default 200 to 2000 µs), so that the sleeping thread is really blocked
//! and so that the same cache and scheduler state is not always measured.
//!
//! Usage: `cargo run --release -p latency_benchmark --example park_wakeup -- [options]`
//!
//! - `--repetitions N` (10,000 by default).
//! - `--spin-us N`: the sleeper spins up to N µs watching the signal before sleeping (0 by
//!   default).
//! - `--cpus D E`: pins the sleeping thread to CPU D and the waker to E (equal: same CPU).
//! - `--pause MIN MAX`: the waker's pause between repetitions, in µs.
//! - `--work-us N`: after the `unpark`, the waker stays busy for N µs without yielding the CPU,
//!   like the voice worker that keeps synthesizing.
//! - `--occupant`: with `--cpus`, a third thread spins without stopping on the sleeper's CPU, like
//!   another process occupying it (the application, the compositor).
//! - `--slice-us N`: the sleeping thread requests a CPU slice of N µs (`sched_setattr`), to evict
//!   the occupant on waking.
//!
//! Prints p50, p95, p99 and maximum in microseconds, how many wake-ups fell during the spin, and
//! the CPU the sleeping thread spent, in total and per wake-up.

#[path = "support/signal_wait.rs"]
mod signal_wait;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use latency_benchmark::confirmed_thread::spawn_confirmed;
use latency_benchmark::percentiles::calculate;
use signal_wait::{Measurement, Quote, wait_signal};

/// What was requested on the command line.
#[derive(Clone, Copy)]
struct Options {
    repetitions: usize,
    rotation: Duration,
    cpus: Option<(u64, u64)>,
    pause_us: (u64, u64),
    work: Duration,
    occupant: bool,
    time_slice: Option<Duration>,
}

/// The samples of a day at the longest usual pause fit well below this.
const MAXIMUM_REPETITIONS: usize = 100_000_000;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = read_options(std::env::args().skip(1))?;
    let quotation = Arc::new(Quote {
        base: Instant::now(),
        output_ns: AtomicU64::new(0),
        armed: AtomicBool::new(false),
        event_signal: AtomicBool::new(false),
    });
    let (identity_send, identity_receive) = mpsc::channel();
    let (begin, beginning) = mpsc::channel();
    let sleeping = {
        let quotation = Arc::clone(&quotation);
        thread::Builder::new()
            .name("dormido".into())
            .spawn(move || sleep_thread(&quotation, options, &identity_send, &beginning))?
    };
    let goal = identity_receive.recv()?;
    let occupant = Occupant::fire(options)?;
    if let Some((_, cpu)) = options.cpus {
        set_item(cpu)?;
    }
    wake(&quotation, &goal, options, &begin);
    occupant.stop_operation()?;
    let mut metric = sleeping.join().map_err(|_| "el hilo dormido murió")??;
    println!("{}", describe(&mut metric, options)?);
    Ok(())
}

/// Reads the options; those missing keep their default. Each option is its name followed by the
/// numbers it takes.
fn read_options(
    call_arguments: impl Iterator<Item = String>,
) -> Result<Options, Box<dyn std::error::Error>> {
    let mut options = Options {
        repetitions: 10_000,
        rotation: Duration::ZERO,
        cpus: None,
        pause_us: (200, 2_000),
        work: Duration::ZERO,
        occupant: false,
        time_slice: None,
    };
    let mut call_arguments = call_arguments.peekable();
    while let Some(selection_option) = call_arguments.next() {
        let mut input_values = Vec::new();
        while let Some(argument) = call_arguments.next_if(|argument| !argument.starts_with("--")) {
            input_values.push(argument.parse::<u64>()?);
        }
        apply(&mut options, &selection_option, &input_values)?;
    }
    // Without a chosen CPU nobody would compete, and the summary would say the opposite.
    if options.occupant && options.cpus.is_none() {
        return Err("--occupant necesita --cpus".into());
    }
    Ok(options)
}

/// Applies an option with its numbers to the options.
fn apply(
    options: &mut Options,
    selection_option: &str,
    input_values: &[u64],
) -> Result<(), String> {
    match (selection_option, input_values) {
        ("--repetitions", [number]) => {
            let count = usize::try_from(*number).ok();
            options.repetitions = count
                .filter(|count| *count <= MAXIMUM_REPETITIONS)
                .ok_or_else(|| format!("no se pueden medir {number} repeticiones"))?;
        }
        ("--spin-us", [number]) => options.rotation = Duration::from_micros(*number),
        ("--cpus", [sleeping, alarm]) => options.cpus = Some((*sleeping, *alarm)),
        ("--pause", [minimum_state, maximum_limit]) => {
            if minimum_state > maximum_limit {
                return Err(format!(
                    "la pausa mínima {minimum_state} supera a la máxima {maximum_limit}"
                ));
            }
            options.pause_us = (*minimum_state, *maximum_limit);
        }
        ("--work-us", [number]) => options.work = Duration::from_micros(*number),
        ("--occupant", []) => options.occupant = true,
        ("--slice-us", [number]) => options.time_slice = Some(Duration::from_micros(*number)),
        _ => {
            return Err(format!(
                "opción desconocida o mal formada: {selection_option} {input_values:?}"
            ));
        }
    }
    Ok(())
}

/// A thread that spins without stopping on the sleeper's CPU, if `--occupant` was requested.
struct Occupant {
    stop_operation: Arc<AtomicBool>,
    threadlet: Option<thread::JoinHandle<()>>,
}

impl Occupant {
    /// Launches it, if requested, pinned to the sleeper's CPU.
    fn fire(options: Options) -> Result<Self, Box<dyn std::error::Error>> {
        let stop_operation = Arc::new(AtomicBool::new(false));
        let threadlet = match options.cpus {
            Some((cpu, _)) if options.occupant => Some(turn_in(cpu, Arc::clone(&stop_operation))?),
            _ => None,
        };
        Ok(Self {
            stop_operation,
            threadlet,
        })
    }

    /// Asks it to stop and waits for it.
    fn stop_operation(self) -> Result<(), Box<dyn std::error::Error>> {
        self.stop_operation.store(true, Ordering::Release);
        match self.threadlet {
            Some(threadlet) => Ok(threadlet.join().map_err(|_| "el ocupante murió")?),
            None => Ok(()),
        }
    }
}

/// A thread that spins on the given CPU until asked to stop; returns once it spins there.
fn turn_in(
    cpu: u64,
    stop_operation: Arc<AtomicBool>,
) -> Result<thread::JoinHandle<()>, Box<dyn std::error::Error>> {
    let pin = move || set_item(cpu).map_err(|error| error.to_string());
    let spin = move || {
        std::hint::spin_loop();
        !stop_operation.load(Ordering::Acquire)
    };
    Ok(spawn_confirmed("ocupante", pin, spin)?)
}

/// Requests an own CPU slice for the calling thread.
#[cfg(target_os = "linux")]
fn request_portion(time_slice: Duration) -> Result<(), Box<dyn std::error::Error>> {
    ffi_linux::request_portion_of_thread(time_slice)?;
    Ok(())
}

/// Outside Linux there is no own slice: `--slice-us` fails.
#[cfg(not(target_os = "linux"))]
fn request_portion(_portion: Duration) -> Result<(), Box<dyn std::error::Error>> {
    Err("la porción propia solo se mide en linux".into())
}

/// Pins the calling thread to a CPU.
#[cfg(target_os = "linux")]
fn set_item(cpu: u64) -> Result<(), Box<dyn std::error::Error>> {
    let mask = ffi_linux::MaskCpu::only(u32::try_from(cpu)?).ok_or("CPU fuera de rango")?;
    ffi_linux::set_thread(&mask)?;
    Ok(())
}

/// Outside Linux there is no affinity: `--cpus` fails.
#[cfg(not(target_os = "linux"))]
fn set_item(_cpu: u64) -> Result<(), Box<dyn std::error::Error>> {
    Err("la afinidad solo se mide en linux".into())
}

#[allow(clippy::cast_precision_loss)]
fn micros(nanos: u64) -> f64 {
    nanos as f64 / 1000.0
}

/// The percentiles of the wake-ups, or that nobody had to wait.
fn percentiles_of(wakeups: &mut [u64]) -> String {
    let Ok(found) = calculate(wakeups) else {
        return "sin percentiles, porque ninguna señal encontró al hilo esperando".to_owned();
    };
    let [p50, p95, p99, most] = [found.p50, found.p95, found.p99, found.greatest].map(micros);
    format!("p50 {p50:.1} us, p95 {p95:.1} us, p99 {p99:.1} us, máximo {most:.1} us")
}

/// Tells the percentiles, the wake-ups caught in the spin, and the sleeping thread's CPU.
fn describe(
    metric: &mut Measurement,
    options: Options,
) -> Result<String, Box<dyn std::error::Error>> {
    let whole = metric.wakeups.len() + metric.without_wait.len();
    if whole == 0 {
        return Err("no hubo ninguna repetición".into());
    }
    let summary = percentiles_of(&mut metric.wakeups);
    let repetitions = u32::try_from(whole.max(1)).unwrap_or(u32::MAX);
    let skipped = match metric.without_wait.len() {
        0 => "0".to_owned(),
        count => {
            let apart = calculate(&mut metric.without_wait)?;
            let [p50, most] = [apart.p50, apart.greatest].map(micros);
            format!("{count} (p50 {p50:.1} us, máximo {most:.1} us)")
        }
    };
    let cpus = options.cpus.map_or_else(
        || "libres".to_owned(),
        |(sleeping, alarm)| format!("{sleeping}/{alarm}"),
    );
    #[allow(clippy::cast_precision_loss)]
    let cpu = if cfg!(target_os = "linux") {
        let percentage =
            100.0 * metric.cpu.as_secs_f64() / metric.wall.as_secs_f64().max(f64::EPSILON);
        let each = (metric.cpu / repetitions).as_secs_f64() * 1e6;
        format!("{percentage:.1} % ({each:.1} us por despertar)")
    } else {
        "sin medir".to_owned()
    };
    Ok(format!(
        "despertar de park_timeout: {} repeticiones, giro {} us, cpus {cpus}, pausa {}-{} us, trabajo {} us, ocupante {}, porción {} us; {summary}; en giro {}; sin esperar {skipped}; cpu del dormido {cpu}",
        metric.wakeups.len(),
        options.rotation.as_micros(),
        options.pause_us.0,
        options.pause_us.1,
        options.work.as_micros(),
        options.occupant,
        options
            .time_slice
            .map_or(0, |time_slice| time_slice.as_micros()),
        metric.in_rotation,
    ))
}

/// The sleeping thread: it arms, spins if requested, sleeps, and records how long it took to
/// return.
fn sleep_thread(
    quotation: &Quote,
    options: Options,
    identity: &mpsc::Sender<thread::Thread>,
    beginning: &mpsc::Receiver<()>,
) -> Result<Measurement, String> {
    if let Some((cpu, _)) = options.cpus {
        set_item(cpu).map_err(|error| error.to_string())?;
    }
    if let Some(time_slice) = options.time_slice {
        request_portion(time_slice).map_err(|error| error.to_string())?;
    }
    let mut metric = Measurement {
        wakeups: Vec::with_capacity(options.repetitions),
        in_rotation: 0,
        without_wait: Vec::with_capacity(options.repetitions),
        cpu: Duration::ZERO,
        wall: Duration::ZERO,
    };
    // The waker needs the `Thread` of this thread to call `unpark` on it.
    identity
        .send(thread::current())
        .map_err(|error| error.to_string())?;
    beginning.recv().map_err(|error| error.to_string())?;
    let cpu_initial = cpu_of_thread();
    let startup_state = Instant::now();
    for _ in 0..options.repetitions {
        quotation.armed.store(true, Ordering::Release);
        let way = wait_signal(quotation, options.rotation);
        let turnaround = quotation.now_ns();
        let output_result = quotation.output_ns.load(Ordering::Relaxed);
        metric.note(way, turnaround.saturating_sub(output_result));
        quotation.event_signal.store(false, Ordering::Release);
    }
    metric.wall = startup_state.elapsed();
    metric.cpu = cpu_of_thread().saturating_sub(cpu_initial);
    Ok(metric)
}

/// The CPU spent by the calling thread, according to the thread's CPU clock.
#[cfg(target_os = "linux")]
fn cpu_of_thread() -> Duration {
    ffi_linux::time_cpu_of_thread()
}

/// Outside Linux the thread's CPU is not measured.
#[cfg(not(target_os = "linux"))]
const fn cpu_of_thread() -> Duration {
    Duration::ZERO
}

/// The waker: random pause, time, signal, `unpark` and the requested work.
fn wake(quotation: &Quote, goal: &thread::Thread, options: Options, begin: &mpsc::Sender<()>) {
    // everybody is in place, so the clocks of the sleeping thread may start, if it is still there
    if begin.send(()).is_err() {
        return;
    }
    let (minimum_state, maximum_limit) = options.pause_us;
    let mut randomness = 0x9E37_79B9_7F4A_7C15_u64;
    for _ in 0..options.repetitions {
        while !quotation.armed.swap(false, Ordering::Acquire) {
            thread::yield_now();
        }
        randomness = following(randomness);
        let pause = minimum_state + randomness % maximum_limit.saturating_sub(minimum_state).max(1);
        thread::sleep(Duration::from_micros(pause));
        quotation
            .output_ns
            .store(quotation.now_ns(), Ordering::Relaxed);
        quotation.event_signal.store(true, Ordering::Release);
        goal.unpark();
        let busy = Instant::now();
        while busy.elapsed() < options.work {
            std::hint::spin_loop();
        }
        while quotation.event_signal.load(Ordering::Acquire) {
            thread::yield_now();
        }
    }
}

/// xorshift64: enough to vary the pauses.
const fn following(mut current_status: u64) -> u64 {
    current_status ^= current_status << 13;
    current_status ^= current_status >> 7;
    current_status ^= current_status << 17;
    current_status
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // Every signal came before the wait, which the scheduler may do with one repetition.
    #[test]
    fn a_measurement_without_waits_is_told() {
        let options = Options {
            repetitions: 1,
            rotation: Duration::ZERO,
            cpus: None,
            pause_us: (0, 0),
            work: Duration::ZERO,
            occupant: false,
            time_slice: None,
        };
        let mut metric = Measurement {
            wakeups: Vec::new(),
            in_rotation: 0,
            without_wait: vec![7],
            cpu: Duration::ZERO,
            wall: Duration::ZERO,
        };
        let text = describe(&mut metric, options).unwrap();
        assert!(text.contains("park_timeout: 0 repeticiones") && text.contains("sin percentiles"));
        assert!(text.contains("sin esperar 1 (p50 0.0 us"), "{text}");
        metric.without_wait.clear();
        assert!(describe(&mut metric, options).is_err());
        metric.wakeups.push(2_000);
        let text = describe(&mut metric, options).unwrap();
        assert!(
            text.contains("p50 2.0 us") && text.contains("sin esperar 0"),
            "{text}"
        );
    }
}
