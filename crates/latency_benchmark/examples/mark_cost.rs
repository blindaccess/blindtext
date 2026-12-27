//! Measures the average cost of `marcar` over 10 million calls. It is only indicative.

use std::hint::black_box;
use std::process::ExitCode;
use std::time::Instant;

use concurrency::create_marks;

const CALLS: u32 = 10_000_000;

fn main() -> ExitCode {
    let Ok((mut output_writer, mut reader)) = create_marks(4096) else {
        eprintln!("no se pudo crear el anillo de marcas");
        return ExitCode::FAILURE;
    };
    let startup_state = Instant::now();
    for i in 0..CALLS {
        output_writer.stamp(1, black_box(i), u64::from(i));
        // Periodic flush to measure the path with space; its cost is included in the figure.
        if i % 2048 == 2047 {
            for mark in reader.pending_items() {
                black_box(mark);
            }
        }
    }
    let total = startup_state.elapsed();
    #[allow(clippy::cast_precision_loss)]
    let middle = total.as_nanos() as f64 / f64::from(CALLS);
    println!(
        "costo medio de marcar: {middle:.1} ns ({CALLS} llamadas, {} perdidas)",
        output_writer.losses()
    );
    ExitCode::SUCCESS
}
