//! Cost of filtering a discarded AT-SPI event, measured on recorded provider messages.

#![allow(clippy::unwrap_used)]

mod common;

use std::hint::black_box;
use std::time::Instant;

use accessible_mirror::{LimitsMirror, Mirror};
use infrastructure_atspi::event_filter::must_decode;
use infrastructure_atspi::input_event::decode_event;
use infrastructure_dbus::{Amount, MessageText, OrderBytes};

use crate::common::{EventValue, signal_event};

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
    let mut mirror = Mirror::new(LimitsMirror {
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

// Decodes the event and reads its value and every property; returns how many properties it read.
fn read_whole(message: &MessageText<'_>) -> Option<usize> {
    let event = decode_event(message).ok()?;
    consume(event.input_value.input_value().ok()?)?;
    let mut properties = 0;
    for entry in event.properties() {
        let (keycode, value) = entry.ok()?;
        consume(keycode)?;
        consume(value)?;
        properties += 1;
    }
    Some(properties)
}

// Reads a value down to its text.
fn consume(value: Amount<'_>) -> Option<()> {
    match value {
        Amount::StringValue(text) => {
            black_box(text.spoken_text().ok()?);
        }
        Amount::Alternative(variant) => consume(variant.input_value().ok()?)?,
        other => {
            black_box(other);
        }
    }
    Some(())
}

// The series of decoding reads the properties, so it notices one that skipping passes over.
#[test]
fn decoding_reads_what_skipping_passes_over() {
    let value = EventValue {
        properties: &[("Name", "zzzz")],
        ..EventValue::default()
    };
    let mut bytes = signal_event(OrderBytes::Small, &value);
    let good = MessageText::decode_message(&bytes).unwrap();
    assert_eq!(read_whole(&good), Some(1));
    let at = bytes
        .windows(4)
        .position(|window| window == b"zzzz")
        .unwrap();
    bytes[at] = 0xff;
    let bad = MessageText::decode_message(&bytes).unwrap();
    let signature = bad.masthead().data_fields.signature_body();
    assert!(bad.message_body().skip_signature(signature).is_ok());
    assert_eq!(read_whole(&bad), None);
}

// Compares the header alone, the discard path, skipping the body and decoding the whole event.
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
        let (decode_p50, decode_p99) = percentiles(batches, warm_up, || {
            let message = MessageText::decode_message(black_box(bytes)).unwrap();
            black_box(read_whole(&message).unwrap());
        });
        println!(
            "{provider} bytes={} decode_ns_p50={decode_p50:.1} decode_ns_p99={decode_p99:.1} \
             header_ns_p50={header_p50:.1} header_ns_p99={header_p99:.1} \
             discard_ns_p50={discard_p50:.1} discard_ns_p99={discard_p99:.1} \
             skip_ns_p50={body_p50:.1} skip_ns_p99={body_p99:.1}",
            bytes.len()
        );
    }
}
