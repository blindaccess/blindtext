//! A request's reply while a storm of low-priority signals floods the same socket.
//! Without `BLINDTEXT_MEASURE_STORM` the gate runs a short check; with it, the full series.

#![allow(clippy::unwrap_used)]

mod common;

#[cfg(target_os = "linux")]
mod linux {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    use infrastructure_atspi::event_channel::{ReceiverEvents, create_channel_events};
    use infrastructure_dbus::{
        ClientLoop, ConfigurationLoop, DataFields, DirectoryPath, EndRequest, Flags,
        InputConnection, LoopDbus, MessageText, ObjectDiagnostic, OrderBytes, ReasonEnd, Reception,
        TypeMessage, WriterMessage,
    };

    use crate::common::{EventValue, couple, signal_event};

    const MEASURE_VARIABLE: &str = "BLINDTEXT_MEASURE_STORM";
    const FULL_SAMPLES: usize = 2_000;
    const SMOKE_SAMPLES: usize = 20;
    const STORM_BURST: usize = 16;
    // The signals that a series has to share the socket with to say something about a storm.
    const STORM_LEAST: u64 = 4 * STORM_BURST as u64;
    // What a storm may add to the slowest replies of the full series.
    const TOLERANCE: Duration = Duration::from_millis(5);
    const TIMEOUT: Duration = Duration::from_secs(5);
    const CONFIGURATION: ConfigurationLoop = ConfigurationLoop {
        requests: 8,
        orders: 8,
        bytes_message: 1024,
        bytes_output: 1024,
        bytes_reception: 65_536,
    };

    // The full series only when the measurement variable is set.
    fn samples() -> usize {
        if std::env::var_os(MEASURE_VARIABLE).is_some() {
            FULL_SAMPLES
        } else {
            SMOKE_SAMPLES
        }
    }

    // An empty method return for the call with `serial`.
    fn reply(serial: u32) -> Vec<u8> {
        let mut buffer = [0_u8; 128];
        let fields = DataFields {
            serial_response: Some(serial),
            ..DataFields::default()
        };
        WriterMessage::new_item(
            &mut buffer,
            OrderBytes::Small,
            TypeMessage::ReturnMethod,
            Flags::default(),
            serial,
            &fields,
        )
        .unwrap()
        .complete()
        .unwrap()
        .to_vec()
    }

    // Reads the next ping call the loop wrote and returns its serial.
    fn call_serial(reader: &mut impl Read) -> u32 {
        let mut bytes = [0_u8; 512];
        let mut length = 0;
        loop {
            let count = reader.read(&mut bytes[length..]).unwrap();
            assert!(count > 0, "the loop closed");
            length += count;
            // a part of the call is not a call yet
            if let Ok(message) = MessageText::decode_message(&bytes[..length]) {
                return message.masthead().fixed.serial;
            }
        }
    }

    #[test]
    fn a_call_in_two_parts_is_read_whole() {
        let call = reply(7);
        let (first, second) = call.split_at(10);
        assert_eq!(call_serial(&mut first.chain(second)), 7);
    }

    // Waits for the request's result while the core drains the published events. A request that
    // ended without its reply is not a fast one.
    fn wait_reply(client: &mut ClientLoop, receiver: &mut ReceiverEvents, context: u64) {
        let upper_bound = Instant::now() + TIMEOUT;
        loop {
            while receiver.receive().is_some() {}
            let pickup = client.gather(|request| {
                assert_eq!(request.context(), context);
                assert_eq!(request.end_point(), EndRequest::Response);
            });
            if pickup.completed_jobs > 0 {
                return;
            }
            assert!(client.wait_results(upper_bound).unwrap(), "no reply");
        }
    }

    /// The end of the test, for the storm and for the answers. The lock alone would not give its turn
    /// to an answer while the storm takes it again and again.
    struct Line {
        stream: Mutex<UnixStream>,
        has_answer: AtomicBool,
    }

    impl Line {
        // Writes an answer before the next burst.
        fn answer(&self, bytes: &[u8]) {
            self.has_answer.store(true, Ordering::Release);
            self.stream.lock().unwrap().write_all(bytes).unwrap();
            self.has_answer.store(false, Ordering::Release);
        }

        fn flood(&self, burst: &[u8]) {
            while self.has_answer.load(Ordering::Acquire) {
                thread::yield_now();
            }
            self.stream.lock().unwrap().write_all(burst).unwrap();
        }
    }

    // Floods the socket with `ChildrenChanged` bursts at `rate` signals per second, or as fast as
    // it can when `rate` is zero, until told to stop.
    fn storm(line: &Line, rate: u64, stop: &AtomicBool, sent: &AtomicU64) {
        let event = signal_event(
            OrderBytes::Small,
            &EventValue {
                member: "ChildrenChanged",
                detail: "add",
                properties: &[],
                ..EventValue::default()
            },
        );
        let burst = event.repeat(STORM_BURST);
        let started = Instant::now();
        let mut bursts = 0_u64;
        while !stop.load(Ordering::Relaxed) {
            line.flood(&burst);
            sent.fetch_add(STORM_BURST as u64, Ordering::Relaxed);
            bursts += 1;
            let nanos = (bursts * STORM_BURST as u64 * 1_000_000_000).checked_div(rate);
            if let Some(wait) =
                nanos.and_then(|due| Duration::from_nanos(due).checked_sub(started.elapsed()))
            {
                thread::sleep(wait);
            }
        }
    }

    // Waits until the storm has sent this many signals.
    fn wait_signals(sent: &AtomicU64, count: u64) {
        let upper_bound = Instant::now() + TIMEOUT;
        while sent.load(Ordering::Relaxed) < count {
            assert!(Instant::now() < upper_bound, "no storm");
            thread::yield_now();
        }
    }

    // Asks for something that the test's end of the socket answers.
    fn send_ping(client: &mut ClientLoop, context: u64) {
        let target = ObjectDiagnostic {
            destination: Some("org.blindtext.Test"),
            file_path: DirectoryPath::new_instance(b"/org/blindtext").unwrap(),
        };
        client
            .send_request(context, Some(TIMEOUT), |buffer, serial| {
                target
                    .ping(buffer, OrderBytes::Small, serial)
                    .map(<[u8]>::len)
            })
            .unwrap();
    }

    // Times each ping reply from its write to the client, with or without a storm. The signals are
    // the ones that were sent while it was timing.
    fn reply_delays(storm_rate: Option<u64>) -> (Vec<u64>, u64, Duration) {
        let (connection, peer) = couple(TIMEOUT);
        // a loop that stops reading or writing ends the test instead of holding it
        peer.set_read_timeout(Some(TIMEOUT)).unwrap();
        peer.set_write_timeout(Some(TIMEOUT)).unwrap();
        let mut reader = peer.try_clone().unwrap();
        let line = Arc::new(Line {
            stream: Mutex::new(peer),
            has_answer: AtomicBool::new(false),
        });
        let mut storage = vec![0_u8; CONFIGURATION.bytes_reception];
        let input_entry =
            InputConnection::new_instance(Reception::new_instance(&mut storage), false);
        let (mut emitter, mut receiver) = create_channel_events(256).unwrap();
        let (threadlet, mut client) =
            LoopDbus::fire(CONFIGURATION, connection, &input_entry, move |message| {
                emitter.publish_value(message);
            })
            .unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let sent = Arc::new(AtomicU64::new(0));
        let flood = storm_rate.map(|rate| {
            let (line, stop, sent) = (Arc::clone(&line), Arc::clone(&stop), Arc::clone(&sent));
            thread::spawn(move || storm(&line, rate, &stop, &sent))
        });
        // The first burst is out before the first ping.
        let least = if flood.is_some() { STORM_LEAST } else { 0 };
        wait_signals(&sent, least.min(1));
        let before = sent.load(Ordering::Relaxed);
        let started = Instant::now();
        let mut delays = Vec::with_capacity(samples());
        while delays.len() < samples() || sent.load(Ordering::Relaxed) - before < least {
            assert!(started.elapsed() < 12 * TIMEOUT, "the storm stopped");
            send_ping(&mut client, delays.len() as u64);
            let answer = reply(call_serial(&mut reader));
            let written = Instant::now();
            line.answer(&answer);
            wait_reply(&mut client, &mut receiver, delays.len() as u64);
            delays.push(u64::try_from(written.elapsed().as_nanos()).unwrap());
        }
        let elapsed = started.elapsed();
        let signals = sent.load(Ordering::Relaxed) - before;
        stop.store(true, Ordering::Relaxed);
        if let Some(flood) = flood {
            flood.join().unwrap();
        }
        client.shut().unwrap();
        assert_eq!(threadlet.wait_until_ready().unwrap(), ReasonEnd::Stopped);
        (delays, signals, elapsed)
    }

    // Whether a storm delays the replies more than what is allowed.
    fn is_delayed(quiet: (u64, u64), loaded: (u64, u64)) -> bool {
        let allowed = u64::try_from(TOLERANCE.as_nanos()).unwrap();
        loaded.0 > quiet.0 + allowed || loaded.1 > quiet.1 + allowed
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

    // One series in words, with the number of times that it measured.
    fn report(storm: &str, delays: &[u64], signals: u64, elapsed: Duration) -> String {
        let (p50, p99) = percentiles(delays.to_vec());
        format!(
            "reply storm={storm} samples={} p50={} µs p99={} µs signals={signals} per_second={}",
            delays.len(),
            micros(p50),
            micros(p99),
            u128::from(signals) * 1_000 / elapsed.as_millis().max(1)
        )
    }

    // A late burst adds samples to the series.
    #[test]
    fn the_report_counts_the_samples_that_were_measured() {
        let delays = vec![1_000; SMOKE_SAMPLES + 5];
        let line = report("flood", &delays, STORM_LEAST, Duration::from_secs(1));
        assert!(line.contains(" samples=25 "), "{line}");
    }

    // Compares the reply delay on a quiet socket and under paced and unpaced storms.
    #[test]
    fn storm_does_not_delay_the_reply() {
        let mut quiet = None;
        for storm_rate in [None, Some(20_000), Some(200_000), Some(0)] {
            let (delays, signals, elapsed) = reply_delays(storm_rate);
            let storm = storm_rate.map_or("none".to_owned(), |rate| {
                if rate == 0 {
                    "flood".to_owned()
                } else {
                    rate.to_string()
                }
            });
            eprintln!("{}", report(&storm, &delays, signals, elapsed));
            let (p50, p99) = percentiles(delays);
            assert_eq!(signals >= STORM_LEAST, storm_rate.is_some());
            // a few replies on a machine that is doing the whole gate say nothing about the delay
            let quiet = *quiet.get_or_insert((p50, p99));
            // without a pace the answer waits behind all that the socket holds
            let is_judged = samples() == FULL_SAMPLES && storm_rate != Some(0);
            assert!(!is_judged || !is_delayed(quiet, (p50, p99)));
        }
    }

    // The comparison notices a series that is slow, whether always or only sometimes.
    #[test]
    fn a_slow_series_is_noticed() {
        let slow = u64::try_from(TOLERANCE.as_nanos()).unwrap() + 1;
        assert!(!is_delayed((100, 200), (100 + slow - 1, 200 + slow - 1)));
        assert!(is_delayed((100, 200), (100 + slow, 200 + slow)));
        assert!(is_delayed((100, 200), (100, 200 + slow)));
    }

    // Files with the names that these tests used are of somebody else now. One that is there already
    // is not touched by this test either.
    #[test]
    fn a_connection_deletes_nothing() {
        let names = ["storm", "e1"].map(|name| {
            std::env::temp_dir().join(format!("blindtext-{name}-{}.sock", std::process::id()))
        });
        let created = names.each_ref().map(|name| {
            let file = std::fs::File::create_new(name);
            file.is_ok_and(|mut file| std::io::Write::write_all(&mut file, b"kept").is_ok())
        });
        // what somebody else has there may be a pipe, so it is not opened
        let node = |name: &std::path::PathBuf| {
            let found = std::fs::symlink_metadata(name).unwrap();
            (std::os::unix::fs::MetadataExt::ino(&found), found.len())
        };
        let before = names.each_ref().map(node);
        drop(couple(TIMEOUT));
        for ((name, before), created) in names.iter().zip(before).zip(created) {
            assert_eq!(node(name), before);
            if created {
                assert_eq!(std::fs::read(name).unwrap(), b"kept");
                std::fs::remove_file(name).unwrap();
            }
        }
    }
}
