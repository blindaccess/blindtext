//! Cost of filtering a discarded AT-SPI event, measured on recorded provider messages.

#![allow(clippy::unwrap_used)]

use std::hint::black_box;
use std::time::Instant;

use infrastructure_atspi::event_filter::must_decode;
use infrastructure_atspi::mirror::{LimitsMirror, Mirror};
use infrastructure_dbus::MessageText;

const BATCH: usize = 1_000;
const BATCH_NS: f64 = 1e9 / 1_000.0;
const FULL_BATCHES: usize = 2_000;
const FULL_WARM_UP: usize = 100;
const SMOKE_BATCHES: usize = 2;
const MEASURE_VARIABLE: &str = "BLINDTEXT_MEASURE_DISCARD";

const RECORDED: [(&str, &[u8]); 3] = [
    (
        "gtk4",
        include_bytes!("../../infrastructure_dbus/tests/recorded/gtk4/focus.dbus"),
    ),
    (
        "firefox",
        include_bytes!("../../infrastructure_dbus/tests/recorded/firefox/focus.dbus"),
    ),
    (
        "chromium",
        include_bytes!("../../infrastructure_dbus/tests/recorded/chromium/focus.dbus"),
    ),
];

// Builds a mirror that knows another application, so every recorded event is inactive.
fn mirror_without_provider() -> Mirror {
    let mut mirror = Mirror::new_item(LimitsMirror {
        applications: 4,
        objects_per_application: 16,
        bytes_arena: 4096,
    })
    .unwrap();
    mirror.register_application(":1.99").unwrap();
    mirror
}

// Times batches of one step and returns the nanoseconds per event at p50 and p99.
fn percentiles(batches: usize, warm_up: usize, mut step: impl FnMut()) -> (f64, f64) {
    for _ in 0..warm_up * BATCH {
        step();
    }
    let mut samples: Vec<f64> = (0..batches)
        .map(|_| {
            let start = Instant::now();
            for _ in 0..BATCH {
                step();
            }
            start.elapsed().as_secs_f64() * BATCH_NS
        })
        .collect();
    samples.sort_by(f64::total_cmp);
    (samples[batches / 2], samples[batches * 99 / 100])
}

// Compares the header alone, the discard path and decoding the whole event body.
// The full series runs in release with BLINDTEXT_MEASURE_DISCARD=1; otherwise a short check.
#[test]
fn discarded_event_cost() {
    let (batches, warm_up) = if std::env::var_os(MEASURE_VARIABLE).is_some() {
        (FULL_BATCHES, FULL_WARM_UP)
    } else {
        (SMOKE_BATCHES, 0)
    };
    let mirror = mirror_without_provider();
    for (provider, bytes) in RECORDED {
        let message = MessageText::decode_message(bytes).unwrap();
        assert!(!must_decode(&mirror, &message), "{provider}");

        let (header_p50, header_p99) = percentiles(batches, warm_up, || {
            black_box(MessageText::decode_message(black_box(bytes)).unwrap());
        });
        let (discard_p50, discard_p99) = percentiles(batches, warm_up, || {
            let message = MessageText::decode_message(black_box(bytes)).unwrap();
            black_box(must_decode(&mirror, &message));
        });
        let (body_p50, body_p99) = percentiles(batches, warm_up, || {
            let message = MessageText::decode_message(black_box(bytes)).unwrap();
            let mut body = message.message_body();
            body.skip_signature(message.masthead().data_fields.signature_body())
                .unwrap();
            black_box(body.remaining());
        });
        println!(
            "{provider} bytes={} header_ns_p50={header_p50:.1} header_ns_p99={header_p99:.1} \
             discard_ns_p50={discard_p50:.1} discard_ns_p99={discard_p99:.1} \
             body_ns_p50={body_p50:.1} body_ns_p99={body_p99:.1}",
            bytes.len()
        );
    }
}
