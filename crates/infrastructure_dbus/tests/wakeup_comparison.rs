//! Wakeup delay of the bus loop, which waits in `epoll`, against a thread blocked in `recv`.
//! Without `BLINDTEXT_MEASURE_WAKEUP` the gate runs a short check; with it, the full series.

#![allow(clippy::unwrap_used)]

mod common;

#[cfg(target_os = "linux")]
mod linux {
    use std::io::{ErrorKind, Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};

    use infrastructure_dbus::{
        ConfigurationLoop, ConnectionUnix, InputConnection, LoopDbus, MessageText, OrderBytes,
        ReasonEnd, Reception,
    };

    const MEASURE_VARIABLE: &str = "BLINDTEXT_MEASURE_WAKEUP";
    const FULL_SAMPLES: usize = 5_000;
    const SMOKE_SAMPLES: usize = 20;
    const PAUSE: Duration = Duration::from_micros(500);
    const TIMEOUT: Duration = Duration::from_secs(5);
    const CONFIGURATION: ConfigurationLoop = ConfigurationLoop {
        requests: 8,
        orders: 8,
        bytes_message: 256,
        bytes_output: 1024,
        bytes_reception: 4096,
    };

    // The full series only when the measurement variable is set.
    fn samples() -> usize {
        if std::env::var_os(MEASURE_VARIABLE).is_some() {
            FULL_SAMPLES
        } else {
            SMOKE_SAMPLES
        }
    }

    // Sends one event after each pause and returns the nanoseconds until the receiver's mark.
    fn ping(peer: &mut UnixStream, event: &[u8], arrived: &mpsc::Receiver<Instant>) -> Vec<u64> {
        let count = samples();
        let mut delays = Vec::with_capacity(count);
        for _ in 0..count {
            thread::sleep(PAUSE);
            let sent = Instant::now();
            peer.write_all(event).unwrap();
            let mark = arrived.recv_timeout(TIMEOUT).unwrap();
            delays.push(u64::try_from(mark.duration_since(sent).as_nanos()).unwrap());
        }
        delays
    }

    // Delays through the real loop: epoll, recvmsg, header check and the signal callback.
    fn loop_delays(event: &[u8]) -> Vec<u64> {
        // A new folder, so nothing of anybody is in the way of the socket.
        let folder = tempfile::tempdir().unwrap();
        let socket_path = folder.path().join("wakeup.sock");
        let server = UnixListener::bind(&socket_path).unwrap();
        let address = crate::common::address::unix_path_address(&socket_path);
        let mut connection =
            ConnectionUnix::establish_connection(&address, Instant::now() + TIMEOUT).unwrap();
        let (mut peer, _) = server.accept().unwrap();
        assert!(connection.confirm_connection().unwrap());
        drop(folder);
        let mut storage = vec![0_u8; CONFIGURATION.bytes_reception];
        let input_entry = InputConnection::new(Reception::new(&mut storage), false);
        let (mark, arrived) = mpsc::channel();
        let (threadlet, mut client) =
            LoopDbus::fire(CONFIGURATION, connection, &input_entry, move |_| {
                let _ = mark.send(Instant::now());
            })
            .unwrap();
        let delays = ping(&mut peer, event, &arrived);
        client.shut().unwrap();
        assert_eq!(threadlet.wait_until_ready().unwrap(), ReasonEnd::Stopped);
        delays
    }

    // CPU time of the calling thread, in nanoseconds.
    fn thread_cpu() -> u64 {
        let schedstat = std::fs::read_to_string("/proc/thread-self/schedstat").unwrap();
        schedstat
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap()
    }

    // Reads one message, spinning on a nonblocking socket for up to `spin` before blocking.
    fn read_after_spin(receiver: &mut UnixStream, buffer: &mut [u8], spin: Duration) -> usize {
        let started = Instant::now();
        receiver.set_nonblocking(true).unwrap();
        let mut early = None;
        while early.is_none() && started.elapsed() < spin {
            match receiver.read(buffer) {
                Ok(read_bytes) => early = Some(read_bytes),
                Err(error) if error.kind() == ErrorKind::WouldBlock => std::hint::spin_loop(),
                Err(error) => panic!("{error}"),
            }
        }
        // the rest of the event is waited for, and not for ever
        receiver.set_nonblocking(false).unwrap();
        receiver.set_read_timeout(Some(TIMEOUT)).unwrap();
        early.unwrap_or_else(|| receiver.read(buffer).unwrap())
    }

    // The spin may find only the first part of an event; the rest comes later.
    #[test]
    fn the_rest_of_an_event_is_waited_for_after_a_spin() {
        let (mut peer, mut receiver) = UnixStream::pair().unwrap();
        peer.write_all(b"ab").unwrap();
        let mut buffer = [0_u8; 4];
        let first = read_after_spin(&mut receiver, &mut buffer, Duration::from_secs(1));
        assert_eq!(first, 2);
        let writer = thread::spawn(move || {
            thread::sleep(Duration::from_millis(20));
            peer.write_all(b"cd").unwrap();
        });
        receiver.read_exact(&mut buffer[first..]).unwrap();
        assert_eq!(&buffer, b"abcd");
        writer.join().unwrap();
    }

    // Delays through a thread in `recv`, after an optional spin, and the thread's CPU time.
    fn receiver_delays(event: &[u8], spin: Duration) -> (Vec<u64>, u64) {
        let (mut peer, mut receiver) = UnixStream::pair().unwrap();
        let (mark, arrived) = mpsc::channel();
        let size = event.len();
        let count = samples();
        let reader = thread::spawn(move || {
            let cpu_start = thread_cpu();
            let mut buffer = vec![0_u8; CONFIGURATION.bytes_reception];
            for _ in 0..count {
                // the first read may bring only a part of the event
                let first = read_after_spin(&mut receiver, &mut buffer, spin);
                assert!((1..=size).contains(&first));
                receiver.read_exact(&mut buffer[first..size]).unwrap();
                MessageText::decode_message(&buffer[..size]).unwrap();
                mark.send(Instant::now()).unwrap();
            }
            thread_cpu() - cpu_start
        });
        let delays = ping(&mut peer, event, &arrived);
        (delays, reader.join().unwrap())
    }

    // The p50 and p99 of a series, in nanoseconds.
    fn percentiles(mut delays: Vec<u64>) -> (u64, u64) {
        delays.sort_unstable();
        let at = |percent: usize| delays[(delays.len() - 1) * percent / 100];
        (at(50), at(99))
    }

    // Nanoseconds as microseconds with one decimal.
    fn micros(nanos: u64) -> String {
        format!("{}.{}", nanos / 1_000, nanos % 1_000 / 100)
    }

    #[test]
    fn loop_and_blocked_thread_wake_for_each_event() {
        let event = crate::common::signal_state_changed(OrderBytes::Small);
        let (loop_p50, loop_p99) = percentiles(loop_delays(&event));
        let (blocked_p50, blocked_p99) = percentiles(receiver_delays(&event, Duration::ZERO).0);
        eprintln!(
            "wakeup samples={} loop p50={} µs p99={} µs; blocked recv p50={} µs p99={} µs",
            samples(),
            micros(loop_p50),
            micros(loop_p99),
            micros(blocked_p50),
            micros(blocked_p99)
        );
        assert!(loop_p50 <= loop_p99 && blocked_p50 <= blocked_p99);
    }

    #[test]
    fn spinning_before_sleep_trades_cpu_for_wakeup() {
        // a 1 ms spin covers the 0.5 ms between events, so the receiver never sleeps
        let event = crate::common::signal_state_changed(OrderBytes::Small);
        let started = Instant::now();
        let (blocked, blocked_cpu) = receiver_delays(&event, Duration::ZERO);
        let blocked_wall = started.elapsed();
        let started = Instant::now();
        let (spinning, spinning_cpu) = receiver_delays(&event, Duration::from_millis(1));
        let spinning_wall = started.elapsed();
        let share = |cpu: u64, wall: Duration| cpu * 100 / u64::try_from(wall.as_nanos()).unwrap();
        let ((blocked_p50, blocked_p99), (spinning_p50, spinning_p99)) =
            (percentiles(blocked), percentiles(spinning));
        eprintln!(
            "spin samples={} blocked p50={} µs p99={} µs cpu={}%; \
             spin 1 ms p50={} µs p99={} µs cpu={}%",
            samples(),
            micros(blocked_p50),
            micros(blocked_p99),
            share(blocked_cpu, blocked_wall),
            micros(spinning_p50),
            micros(spinning_p99),
            share(spinning_cpu, spinning_wall)
        );
        assert!(spinning_cpu > 0 && blocked_cpu > 0);
    }
}
