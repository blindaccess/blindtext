//! Stage E1: from the moment the socket turns readable to the filtered event leaving `hilo_bus`.
//! Without `BLINDTEXT_MEASURE_E1` the gate runs a short check; with it, the full series.

#![allow(clippy::unwrap_used)]

mod common;

#[cfg(target_os = "linux")]
mod linux {
    use std::io::Write;
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};

    use infrastructure_atspi::event_channel::create_channel_events;
    use infrastructure_dbus::{ConfigurationLoop, InputConnection, LoopDbus, ReasonEnd, Reception};

    use crate::common::couple;

    const MEASURE_VARIABLE: &str = "BLINDTEXT_MEASURE_E1";
    const FULL_SAMPLES: usize = 5_000;
    const SMOKE_SAMPLES: usize = 20;
    const PAUSE: Duration = Duration::from_micros(500);
    const TIMEOUT: Duration = Duration::from_secs(5);
    const BUDGET: Duration = Duration::from_micros(200);
    const CONFIGURATION: ConfigurationLoop = ConfigurationLoop {
        requests: 8,
        orders: 8,
        bytes_message: 1024,
        bytes_output: 1024,
        bytes_reception: 8192,
    };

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

    // The full series only when the measurement variable is set.
    fn samples() -> usize {
        if std::env::var_os(MEASURE_VARIABLE).is_some() {
            FULL_SAMPLES
        } else {
            SMOKE_SAMPLES
        }
    }

    // Writes one recorded event per pause and returns the nanoseconds until it was published.
    fn e1_delays(event: &[u8]) -> Vec<u64> {
        let (connection, mut peer) = couple(TIMEOUT);
        let mut storage = vec![0_u8; CONFIGURATION.bytes_reception];
        let input_entry = InputConnection::new(Reception::new(&mut storage), false);
        let (mut emitter, mut receiver) = create_channel_events(64).unwrap();
        let (mark, published) = mpsc::channel();
        // The production callback: filter, copy and publish to the core; then take the mark.
        let (threadlet, mut client) =
            LoopDbus::fire(CONFIGURATION, connection, &input_entry, move |message| {
                emitter.publish_value(message);
                let _ = mark.send(Instant::now());
            })
            .unwrap();
        let count = samples();
        let mut delays = Vec::with_capacity(count);
        for _ in 0..count {
            thread::sleep(PAUSE);
            let readable = Instant::now();
            peer.write_all(event).unwrap();
            let left = published.recv_timeout(TIMEOUT).unwrap();
            assert!(receiver.receive().is_some(), "the filter dropped the event");
            delays.push(u64::try_from(left.duration_since(readable).as_nanos()).unwrap());
        }
        client.shut().unwrap();
        assert_eq!(threadlet.wait_until_ready().unwrap(), ReasonEnd::Stopped);
        delays
    }

    // The 50th and 99th percentiles of the delays.
    fn percentiles(mut delays: Vec<u64>) -> (u64, u64) {
        delays.sort_unstable();
        let at = |percent: usize| delays[(delays.len() - 1) * percent / 100];
        (at(50), at(99))
    }

    // Nanoseconds as microseconds with one decimal.
    fn micros(nanos: u64) -> String {
        format!("{}.{}", nanos / 1_000, nanos % 1_000 / 100)
    }

    // The budget is kept when the 99th percentile of the series is inside it.
    fn keeps_budget(delays: Vec<u64>) -> bool {
        u128::from(percentiles(delays).1) <= BUDGET.as_nanos()
    }

    #[test]
    fn a_series_over_the_budget_is_not_accepted() {
        assert!(!keeps_budget(vec![2_000_000; FULL_SAMPLES]));
        assert!(keeps_budget(vec![100_000; FULL_SAMPLES]));
        let mut tail = vec![100_000; FULL_SAMPLES];
        tail[FULL_SAMPLES * 98 / 100..].fill(2_000_000);
        assert!(!keeps_budget(tail));
    }

    // Delivers each recorded provider event; the full series is judged against the budget.
    #[test]
    fn readable_socket_to_filtered_event() {
        for (provider, event) in RECORDED {
            let delays = e1_delays(event);
            let (p50, p99) = percentiles(delays.clone());
            eprintln!(
                "e1 provider={provider} samples={} p50={} µs p99={} µs budget={} µs",
                samples(),
                micros(p50),
                micros(p99),
                BUDGET.as_micros()
            );
            // a few events on a machine that is doing the whole gate say nothing about the budget
            assert!(
                samples() != FULL_SAMPLES || keeps_budget(delays),
                "{provider}"
            );
        }
    }
}
