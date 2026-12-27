//! The same thread observes both paths; `Instant` is not mixed with `input_event`.
use crate::virtual_keyboards::{
    Outcome, failure, file_path, make, open_monotonic, receive, transmit_message, wait_node,
};
use ffi_linux::{
    CaptureInput, Errno, ErrorReadingInput, EventInputRaw, KeyboardVirtual, StateKeyVirtual,
    count_reservations,
};
use infrastructure_input::{PolicyReinjection, ProgressReinjection, ReinjectorKeyboard};
use std::{
    io::{self, Write},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const WARMUP: u32 = 20;
const PAIRS: u32 = 500;
const ROWS: usize = (WARMUP as usize + PAIRS as usize) * 4;
const TIMEOUT: Duration = Duration::from_secs(2);

enum Transport {
    Directo,
    Reinjected(Box<ReinjectorKeyboard>),
}

struct Traversal {
    transport: Transport,
    observer: CaptureInput,
    source_object: KeyboardVirtual,
}

impl Traversal {
    fn new_item(object_name: &str, reinject: bool) -> Outcome<Self> {
        let codes: Vec<_> = (1..=31).chain([42, 48]).collect();
        let source_object = make(object_name, &codes)?;
        let capture = open_monotonic(wait_node(&file_path(&source_object))?)?.capture_record()?;
        let (transport, observer) = if reinject {
            prepare_destination(object_name, &codes, capture)?
        } else {
            (Transport::Directo, capture)
        };
        Ok(Self {
            transport,
            observer,
            source_object,
        })
    }

    fn pump(&mut self) -> Outcome<()> {
        if let Transport::Reinjected(engine) = &mut self.transport {
            let upper_bound = Instant::now() + TIMEOUT;
            for _ in 0..1024 {
                if engine.move_ahead()? == ProgressReinjection::WithoutData {
                    return Ok(());
                }
                if Instant::now() >= upper_bound {
                    break;
                }
            }
            return Err(failure("medicion.presupuesto_motor").into());
        }
        Ok(())
    }

    fn measure(
        &mut self,
        source_code: u16,
        current_status: StateKeyVirtual,
        base: Instant,
    ) -> Outcome<Interval> {
        check_empty(&mut self.observer)?;
        let start_ns = now_ns(base)?;
        transmit_message(&mut self.source_object, source_code, current_status)?;
        self.pump()?;
        let events = receive::<2>(&mut self.observer)?;
        let end_ns = now_ns(base)?;
        validate_report(&events, source_code, current_status)?;
        check_empty(&mut self.observer)?;
        Interval::new_item(start_ns, end_ns)
    }
}

fn prepare_destination(
    object_name: &str,
    codes: &[u16],
    capture: CaptureInput,
) -> Outcome<(Transport, CaptureInput)> {
    let destination = make(&format!("{object_name}-salida"), codes)?;
    let observer = open_monotonic(wait_node(&file_path(&destination))?)?.capture_record()?;
    let engine = ReinjectorKeyboard::from_source_in_idle(
        capture,
        destination,
        PolicyReinjection::new_instance(&[])?,
    )?;
    Ok((Transport::Reinjected(Box::new(engine)), observer))
}

#[derive(Clone, Copy)]
struct Interval {
    start_ns: u64,
    end_ns: u64,
}

impl Interval {
    fn new_item(start_ns: u64, end_ns: u64) -> Outcome<Self> {
        if end_ns <= start_ns || u128::from(end_ns - start_ns) > TIMEOUT.as_nanos() {
            return Err(failure("medicion.intervalo_invalido").into());
        }
        Ok(Self { start_ns, end_ns })
    }
}

struct Record {
    couple: u32,
    reinjected: bool,
    source_code: u16,
    input_value: i32,
    interval: Interval,
}

pub fn execute() -> Outcome<()> {
    let object_name = format!(
        "bt-lat-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    );
    let mut directo = Traversal::new_item(&format!("{object_name}-base"), false)?;
    let mut reinjected = Traversal::new_item(&format!("{object_name}-rein"), true)?;
    let mut rows = Vec::with_capacity(ROWS);
    let (_, positive) = count_reservations(|| std::hint::black_box(vec![0_u8; 4096]));
    assert!(positive > 0, "control de reservas inactivo");
    let base = Instant::now();
    for couple in 1..=WARMUP + PAIRS {
        let source_code = [30, 48, 42][(couple as usize - 1) % 3];
        for current_status in [
            StateKeyVirtual::PressedKey,
            StateKeyVirtual::ReleasedResource,
        ] {
            let order = if couple % 2 == 0 {
                [true, false]
            } else {
                [false, true]
            };
            for rein in order {
                let traversal = if rein { &mut reinjected } else { &mut directo };
                let (interval, reservations) =
                    count_reservations(|| traversal.measure(source_code, current_status, base));
                let interval = interval?;
                assert_eq!(reservations, 0, "el recorrido medido reservó memoria Rust");
                rows.push(Record {
                    couple,
                    reinjected: rein,
                    source_code,
                    input_value: current_status as i32,
                    interval,
                });
            }
        }
    }
    drop(reinjected);
    drop(directo);
    author(&rows)
}

fn author(rows: &[Record]) -> Outcome<()> {
    assert_eq!(rows.len(), ROWS);
    let mut output_result = io::BufWriter::new(io::stdout().lock());
    writeln!(
        output_result,
        "secuencia,par,fase,recorrido,codigo,valor,inicio_ns,fin_ns,delta_ns"
    )?;
    for (item_index, r) in rows.iter().enumerate() {
        let phase = if r.couple <= WARMUP {
            "calentamiento"
        } else {
            "medicion"
        };
        let traversal = if r.reinjected {
            "reinyectado"
        } else {
            "directo"
        };
        writeln!(
            output_result,
            "{},{},{},{},{},{},{},{},{}",
            item_index + 1,
            r.couple,
            phase,
            traversal,
            r.source_code,
            r.input_value,
            r.interval.start_ns,
            r.interval.end_ns,
            r.interval.end_ns - r.interval.start_ns
        )?;
    }
    output_result.flush()?;
    Ok(())
}

fn now_ns(base: Instant) -> Outcome<u64> {
    Ok(u64::try_from(base.elapsed().as_nanos())?)
}

fn check_empty(capture: &mut CaptureInput) -> Outcome<()> {
    let mut remaining_excess = [EventInputRaw::default(); 1];
    match capture.read_from(&mut remaining_excess) {
        Err(ErrorReadingInput::Platform(Errno::AGAIN)) => Ok(()),
        Err(error) => Err(error.into()),
        Ok(_) => Err(failure("medicion.eventos_sobrantes").into()),
    }
}

fn validate_report(
    events: &[EventInputRaw; 2],
    source_code: u16,
    current_status: StateKeyVirtual,
) -> Outcome<()> {
    let anticipated = [(1, source_code, current_status as i32), (0, 0, 0)];
    if events
        .iter()
        .zip(anticipated)
        .any(|(e, x)| (e.value_type, e.source_code, e.input_value) != x)
    {
        return Err(failure("medicion.informe_distinto").into());
    }
    Ok(())
}
