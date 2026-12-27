//! Measures how long a thread asleep in `park_timeout` takes to return when another thread calls
//! `unpark` on it: the wake-up of the loop without kernel polling (f11.029).
//!
//! The waker thread takes the monotonic time (`Instant`, which on Linux is `CLOCK_MONOTONIC`) right
//! before calling `unpark`; the sleeping thread takes the time on returning from `park_timeout`.
//! The difference includes the `unpark` call and the context switch. Between repetitions the waker
//! waits a random pause (by default 200 to 2000 µs), so that the sleeping thread is really blocked
//! and so that the same cache and scheduler state is not always measured.
//!
//! uso: `cargo run --release -p latency_benchmark --example park_wakeup -- [opciones]`
//!
//! - `--repeticiones N` (10,000 by default).
//! - `--giro-us N`: the sleeper spins up to N µs watching the signal before sleeping (0 by
//!   default).
//! - `--cpus D E`: pins the sleeping thread to CPU D and the waker to E (equal: same CPU).
//! - `--pausa MIN MAX`: the waker's pause between repetitions, in µs.
//! - `--trabajo-us N`: after the `unpark`, the waker stays busy for N µs without yielding the CPU,
//!   like the voice worker that keeps synthesizing.
//! - `--ocupante`: with `--cpus`, a third thread spins without stopping on the sleeper's CPU, like
//!   another process occupying it (the application, the compositor).
//! - `--porcion-us N`: the sleeping thread requests a CPU slice of N µs (`sched_setattr`), to evict
//!   the occupant on waking.
//!
//! Prints p50, p95, p99 and maximum in microseconds, how many wake-ups fell during the spin, and
//! the CPU the sleeping thread spent, in total and per wake-up.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use latency_benchmark::percentiles::calculate;

/// Cap for each `park_timeout` of the sleeping thread: it only prevents hanging if something goes
/// wrong.
const LIMIT_PARK: Duration = Duration::from_secs(2);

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

/// What the two threads share.
struct Quote {
    base: Instant,
    /// Time (ns since `base`) at which the waker did `unpark`.
    output_ns: AtomicU64,
    /// The sleeping thread is about to enter its wait.
    armed: AtomicBool,
    /// The waker has already taken its time and called `unpark`.
    event_signal: AtomicBool,
}

impl Quote {
    fn now_ns(&self) -> u64 {
        u64::try_from(self.base.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }
}

/// The samples of a day at the longest usual pause fit well below this.
const MAXIMUM_REPETITIONS: usize = 100_000_000;

/// What the sleeping thread measures.
struct Measurement {
    wakeups: Vec<u64>,
    in_rotation: usize,
    cpu: Duration,
    wall: Duration,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = read_options(std::env::args().skip(1))?;
    let quotation = Arc::new(Quote {
        base: Instant::now(),
        output_ns: AtomicU64::new(0),
        armed: AtomicBool::new(false),
        event_signal: AtomicBool::new(false),
    });
    let (identity_send, identity_receive) = mpsc::channel();
    let sleeping = {
        let quotation = Arc::clone(&quotation);
        thread::Builder::new()
            .name("dormido".into())
            .spawn(move || sleep_thread(&quotation, options, &identity_send))?
    };
    let goal = identity_receive.recv()?;
    let occupant = Occupant::fire(options)?;
    if let Some((_, cpu)) = options.cpus {
        set_item(cpu)?;
    }
    wake(&quotation, &goal, options);
    occupant.stop_operation()?;
    let mut metric = sleeping.join().map_err(|_| "el hilo dormido murió")??;
    print_output(&mut metric, options)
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
        while let Some(input_value) =
            call_arguments.next_if(|spoken_text| !spoken_text.starts_with("--"))
        {
            input_values.push(input_value.parse::<u64>()?);
        }
        apply(&mut options, &selection_option, &input_values)?;
    }
    // Without a chosen CPU nobody would compete, and the summary would say the opposite.
    if options.occupant && options.cpus.is_none() {
        return Err("--ocupante necesita --cpus".into());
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
        ("--repeticiones", [number]) => {
            let count = usize::try_from(*number).ok();
            options.repetitions = count
                .filter(|count| *count <= MAXIMUM_REPETITIONS)
                .ok_or_else(|| format!("no se pueden medir {number} repeticiones"))?;
        }
        ("--giro-us", [number]) => options.rotation = Duration::from_micros(*number),
        ("--cpus", [sleeping, alarm]) => options.cpus = Some((*sleeping, *alarm)),
        ("--pausa", [minimum_state, maximum_limit]) => {
            if minimum_state > maximum_limit {
                return Err(format!(
                    "la pausa mínima {minimum_state} supera a la máxima {maximum_limit}"
                ));
            }
            options.pause_us = (*minimum_state, *maximum_limit);
        }
        ("--trabajo-us", [number]) => options.work = Duration::from_micros(*number),
        ("--ocupante", []) => options.occupant = true,
        ("--porcion-us", [number]) => options.time_slice = Some(Duration::from_micros(*number)),
        _ => {
            return Err(format!(
                "opción desconocida o mal formada: {selection_option} {input_values:?}"
            ));
        }
    }
    Ok(())
}

/// A thread that spins without stopping on the sleeper's CPU, if `--ocupante` was requested.
struct Occupant {
    stop_operation: Arc<AtomicBool>,
    threadlet: Option<thread::JoinHandle<Result<(), String>>>,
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
            Some(threadlet) => Ok(threadlet.join().map_err(|_| "el ocupante murió")??),
            None => Ok(()),
        }
    }
}

/// A thread that spins on the given CPU until asked to stop.
fn turn_in(
    cpu: u64,
    stop_operation: Arc<AtomicBool>,
) -> Result<thread::JoinHandle<Result<(), String>>, Box<dyn std::error::Error>> {
    let threadlet = thread::Builder::new()
        .name("ocupante".into())
        .spawn(move || {
            set_item(cpu).map_err(|error| error.to_string())?;
            while !stop_operation.load(Ordering::Acquire) {
                std::hint::spin_loop();
            }
            Ok(())
        })?;
    Ok(threadlet)
}

/// Requests an own CPU slice for the calling thread.
#[cfg(target_os = "linux")]
fn request_portion(time_slice: Duration) -> Result<(), Box<dyn std::error::Error>> {
    ffi_linux::request_portion_of_thread(time_slice)?;
    Ok(())
}

/// Outside Linux there is no own slice: `--porcion-us` fails.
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

/// Prints the percentiles, the wake-ups caught in the spin, and the sleeping thread's CPU.
fn print_output(
    metric: &mut Measurement,
    options: Options,
) -> Result<(), Box<dyn std::error::Error>> {
    let summary = calculate(&mut metric.wakeups)?;
    let repetitions = u32::try_from(metric.wakeups.len().max(1)).unwrap_or(u32::MAX);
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
    println!(
        "despertar de park_timeout: {} repeticiones, giro {} us, cpus {cpus}, pausa {}-{} us, trabajo {} us, ocupante {}, porción {} us; p50 {:.1} us, p95 {:.1} us, p99 {:.1} us, máximo {:.1} us; en giro {}; cpu del dormido {cpu}",
        metric.wakeups.len(),
        options.rotation.as_micros(),
        options.pause_us.0,
        options.pause_us.1,
        options.work.as_micros(),
        options.occupant,
        options
            .time_slice
            .map_or(0, |time_slice| time_slice.as_micros()),
        micros(summary.p50),
        micros(summary.p95),
        micros(summary.p99),
        micros(summary.greatest),
        metric.in_rotation,
    );
    Ok(())
}

/// The sleeping thread: it arms, spins if requested, sleeps, and records how long it took to
/// return.
fn sleep_thread(
    quotation: &Quote,
    options: Options,
    identity: &mpsc::Sender<thread::Thread>,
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
        cpu: Duration::ZERO,
        wall: Duration::ZERO,
    };
    // The waker needs the `Thread` of this thread to call `unpark` on it.
    identity
        .send(thread::current())
        .map_err(|error| error.to_string())?;
    let cpu_initial = cpu_of_thread();
    let startup_state = Instant::now();
    for _ in 0..options.repetitions {
        quotation.armed.store(true, Ordering::Release);
        if rotate(quotation, options.rotation) {
            metric.in_rotation += 1;
        }
        while !quotation.event_signal.load(Ordering::Acquire) {
            thread::park_timeout(LIMIT_PARK);
        }
        let turnaround = quotation.now_ns();
        let output_result = quotation.output_ns.load(Ordering::Relaxed);
        metric
            .wakeups
            .push(turnaround.saturating_sub(output_result));
        quotation.event_signal.store(false, Ordering::Release);
    }
    metric.wall = startup_state.elapsed();
    metric.cpu = cpu_of_thread().saturating_sub(cpu_initial);
    Ok(metric)
}

/// Spins until `giro`, watching the signal; `true` if the signal arrived while spinning.
fn rotate(quotation: &Quote, rotation: Duration) -> bool {
    if rotation.is_zero() {
        return false;
    }
    let startup_state = Instant::now();
    while startup_state.elapsed() < rotation {
        if quotation.event_signal.load(Ordering::Acquire) {
            return true;
        }
        for _ in 0..32 {
            std::hint::spin_loop();
        }
    }
    false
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
fn wake(quotation: &Quote, goal: &thread::Thread, options: Options) {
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
