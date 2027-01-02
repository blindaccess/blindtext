//! The loop against a local socket, without a daemon: partial writes, full rings, closing and
//! cancelling. Requests with no server end by deadline, by cancellation, or on close.

#![forbid(unsafe_code)]

mod common;

#[cfg(not(target_os = "linux"))]
#[test]
#[ignore = "el lazo usa epoll, eventfd y timerfd: requiere linux"]
fn loop_requires_linux() {}

#[cfg(target_os = "linux")]
mod linux {
    use std::error::Error;
    use std::io::{Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, OnceLock, mpsc};
    use std::thread;
    use std::time::{Duration, Instant};

    use infrastructure_dbus::{
        ClientLoop, ConfigurationLoop, ConnectionUnix, DataFields, DirectoryPath, EndRequest,
        ErrorLoop, Flags, IdentifierRequest, InputConnection, LoopDbus, MessageText,
        MethodSignature, ObjectDiagnostic, OrderBytes, ReasonEnd, Reception, StringValue,
        ThreadLoop, TypeMessage, WriterMessage,
    };

    type Outcome<T> = Result<T, Box<dyn Error>>;
    const TIMEOUT: Duration = Duration::from_secs(5);
    const STALLED: Duration = Duration::from_secs(20);
    const MESSAGES: u32 = 3000;

    /// One production end and the other, a test end.
    fn couple() -> Outcome<(ConnectionUnix, UnixStream)> {
        let folder = tempfile::tempdir()?;
        let socket_path = folder.path().join("loop.sock");
        let server = UnixListener::bind(&socket_path)?;
        let direction_value = super::common::address::unix_path_address(&socket_path);
        let mut connection = ConnectionUnix::establish_connection(
            &direction_value,
            Instant::now() + Duration::from_secs(2),
        )?;
        let (peer, _) = server.accept()?;
        assert!(connection.confirm_connection()?);
        // a side that stops does not hold the other one, nor the end of the test
        peer.set_read_timeout(Some(STALLED))?;
        peer.set_write_timeout(Some(STALLED))?;
        Ok((connection, peer))
    }

    /// Collects results until the loop has finished and none remain.
    fn collect_until_the_shutdown(client: &mut ClientLoop) -> Outcome<Vec<(u64, EndRequest)>> {
        let mut collected_items = Vec::new();
        let upper_bound = Instant::now() + TIMEOUT;
        loop {
            let pickup = client.gather(|completed_record| {
                collected_items.push((completed_record.context(), completed_record.end_point()));
            });
            if pickup.closed_item {
                return Ok(collected_items);
            }
            if pickup.completed_jobs == 0 && !client.wait_results(upper_bound)? {
                return Err("el lazo no terminó a tiempo".into());
            }
        }
    }

    /// Reads the serials of the messages until all have arrived. Returns the socket too, because it
    /// has to stay open until the loop stops.
    fn read_serials(mut peer: UnixStream) -> Outcome<(Vec<u32>, UnixStream)> {
        let mut storage = vec![0_u8; 16384];
        let mut reception = Reception::new(&mut storage);
        let mut serials = Vec::with_capacity(MESSAGES as usize);
        let upper_bound = Instant::now() + STALLED;
        while serials.len() < MESSAGES as usize && Instant::now() < upper_bound {
            let count = peer.read(reception.space_free())?;
            reception.confirm(count)?;
            while let Some(bytes) = reception.first_message()? {
                serials.push(MessageText::decode_message(bytes)?.masthead().fixed.serial);
                reception.consume_first_message()?;
            }
        }
        Ok((serials, peer))
    }

    /// Repeats an order while the ring is full.
    fn insist<T>(mut order: impl FnMut() -> Result<T, ErrorLoop>) -> Result<T, ErrorLoop> {
        let upper_bound = Instant::now() + STALLED;
        loop {
            match order() {
                Err(ErrorLoop::CommandsFull) if Instant::now() < upper_bound => {
                    thread::sleep(Duration::from_millis(1));
                }
                outcome => return outcome,
            }
        }
    }

    /// Checks that each request ended once, closed by the loop.
    fn assert_all_closed(mut collected_items: Vec<(u64, EndRequest)>) {
        collected_items.sort_unstable_by_key(|(context, _)| *context);
        let expected: Vec<_> = (0..u64::from(MESSAGES))
            .map(|context| (context, EndRequest::ClosedState))
            .collect();
        assert_eq!(collected_items, expected);
    }

    #[test]
    fn partial_writes_arrive_complete_and_in_order() -> Outcome<()> {
        let (connection, peer) = couple()?;
        let configuration = ConfigurationLoop {
            requests: 4096,
            orders: 64,
            bytes_message: 512,
            bytes_output: 4096,
            bytes_reception: 8192,
        };
        let mut storage = vec![0_u8; 8192];
        let input_entry = InputConnection::new(Reception::new(&mut storage), false);
        let (threadlet, mut client) =
            LoopDbus::fire(configuration, connection, &input_entry, |_| {})?;
        // The other end does not read until the socket fills; afterward it counts the messages.
        let (begin_state, wait_start) = mpsc::channel::<()>();
        let reader = thread::spawn(move || {
            wait_start.recv().map_err(|error| error.to_string())?;
            read_serials(peer).map_err(|error| error.to_string())
        });

        let destination = format!("org.blindtext.{}", "Largo".repeat(40));
        let accessible_object = ObjectDiagnostic {
            destination: Some(&destination),
            path: DirectoryPath::new(b"/org/blindtext")?,
        };
        let accepted: Result<Vec<u32>, ErrorLoop> = (0..u64::from(MESSAGES))
            .map(|context| {
                insist(|| ping(&mut client, &accessible_object, context, None))
                    .map(IdentifierRequest::serial)
            })
            .collect();
        let Ok(accepted) = accepted else {
            // If the loop stopped on its own, the real reason is in its result.
            let end_point = threadlet.stop_and_wait();
            return Err(format!("{accepted:?}; el lazo terminó con {end_point:?}").into());
        };
        // All of them are far more than what a socket that nobody reads takes, so the loop had to
        // stop in the middle.
        thread::sleep(Duration::from_millis(50));
        begin_state.send(())?;
        let (arrived, peer) = reader.join().map_err(|_| "pánico en el lector")??;
        stop(&mut client, threadlet)?;
        assert_eq!(arrived, accepted);
        drop(peer);
        // The requests with no reply all ended with an error on close.
        assert_all_closed(collect_until_the_shutdown(&mut client)?);
        Ok(())
    }

    // Run what waits for the loop in another thread, within a limit. A loop that sleeps through its
    // stop is woken by closing the other end, so the test ends and tells it.
    fn within<T: Send + 'static>(
        peer: UnixStream,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Outcome<(T, UnixStream)> {
        let (done, ended) = mpsc::channel();
        thread::spawn(move || done.send(work()));
        if let Ok(value) = ended.recv_timeout(TIMEOUT) {
            return Ok((value, peer));
        }
        drop(peer);
        let _ = ended.recv_timeout(TIMEOUT);
        Err("the loop did not end in time".into())
    }

    /// The turns of a loop, and where the kernel tells what its thread does.
    #[derive(Clone, Default)]
    struct Turns {
        stat: Arc<OnceLock<std::path::PathBuf>>,
        count: Arc<AtomicU64>,
    }

    impl Turns {
        // Note a turn of the thread that calls.
        fn note(&self) {
            self.stat.get_or_init(|| {
                let thread = std::fs::read_link("/proc/thread-self").unwrap_or_default();
                std::path::Path::new("/proc").join(thread).join("stat")
            });
            self.count.fetch_add(1, Ordering::AcqRel);
        }
    }

    // Start a loop that tells its thread in each turn, the last thing before it goes to sleep.
    fn fire_watched(
        connection: ConnectionUnix,
        input_entry: &InputConnection<'_>,
    ) -> Outcome<(ThreadLoop, ClientLoop, Turns)> {
        let turns = Turns::default();
        let noted = turns.clone();
        let guard = move || {
            noted.note();
            (None, false)
        };
        let (threadlet, client) =
            LoopDbus::launch_with_guard(SMALL, connection, input_entry, |_| {}, guard)?;
        Ok((threadlet, client, turns))
    }

    // Wait until the loop sleeps with nothing left to do. Only then a stop needs its own notice.
    fn wait_asleep(turns: &Turns) -> Outcome<()> {
        wait_asleep_until(turns, Instant::now() + TIMEOUT)
    }

    fn wait_asleep_until(turns: &Turns, limit: Instant) -> Outcome<()> {
        while Instant::now() < limit {
            let before = turns.count.load(Ordering::Acquire);
            let state = match turns.stat.get() {
                Some(stat) => std::fs::read_to_string(stat)?,
                None => String::new(),
            };
            let is_asleep = state
                .rsplit_once(") ")
                .is_some_and(|(_, rest)| rest.starts_with('S'));
            if is_asleep && turns.count.load(Ordering::Acquire) == before {
                return Ok(());
            }
            thread::yield_now();
        }
        Err("the loop never slept".into())
    }

    // A loop that goes round without sleeping is a failure in its time, however many turns it tells.
    #[test]
    fn a_loop_that_never_sleeps_is_told_in_time() {
        let turns = Turns::default();
        let (spun, is_over) = (turns.clone(), Arc::new(AtomicBool::new(false)));
        let ends = Arc::clone(&is_over);
        let spinning = thread::spawn(move || {
            while !ends.load(Ordering::Acquire) {
                spun.note();
            }
        });
        let start = Instant::now();
        let outcome = wait_asleep_until(&turns, start + Duration::from_millis(200));
        let waited = start.elapsed();
        is_over.store(true, Ordering::Release);
        assert!(spinning.join().is_ok());
        assert!(outcome.is_err() && waited < TIMEOUT, "{waited:?}");
    }

    /// Small configuration for the tests that do not need volume.
    const SMALL: ConfigurationLoop = ConfigurationLoop {
        requests: 8,
        orders: 8,
        bytes_message: 256,
        bytes_output: 1024,
        bytes_reception: 4096,
    };

    fn accessible_object() -> Outcome<ObjectDiagnostic<'static>> {
        Ok(ObjectDiagnostic {
            destination: Some("org.blindtext.Test"),
            path: DirectoryPath::new(b"/org/blindtext")?,
        })
    }

    fn ping(
        client: &mut ClientLoop,
        accessible_object: &ObjectDiagnostic<'_>,
        context: u64,
        deadline: Option<Duration>,
    ) -> Result<IdentifierRequest, ErrorLoop> {
        client.send_request(context, deadline, |buffer_data, serial| {
            accessible_object
                .ping(buffer_data, OrderBytes::Small, serial)
                .map(<[u8]>::len)
        })
    }

    /// Collects until it has `quantity` results, waiting for the loop's signal.
    fn gather(client: &mut ClientLoop, quantity: usize) -> Outcome<Vec<(u64, EndRequest)>> {
        let mut collected_items = Vec::new();
        let upper_bound = Instant::now() + TIMEOUT;
        while collected_items.len() < quantity {
            let pickup = client.gather(|completed_record| {
                collected_items.push((completed_record.context(), completed_record.end_point()));
            });
            if pickup.completed_jobs == 0 && !client.wait_results(upper_bound)? {
                return Err(format!("faltan resultados: hay {}", collected_items.len()).into());
            }
        }
        Ok(collected_items)
    }

    /// Checks that no order enters, and that none of them waits.
    fn assert_ring_is_full(
        client: &mut ClientLoop,
        accessible_object: &ObjectDiagnostic<'_>,
        first_element: IdentifierRequest,
    ) {
        let startup_state = Instant::now();
        assert!(matches!(
            ping(client, accessible_object, 3, None),
            Err(ErrorLoop::CommandsFull)
        ));
        assert!(matches!(
            client.cancel(first_element),
            Err(ErrorLoop::CommandsFull)
        ));
        assert!(matches!(client.shut(), Err(ErrorLoop::CommandsFull)));
        assert!(
            startup_state.elapsed() < Duration::from_secs(1),
            "no bloquea"
        );
    }

    #[test]
    fn full_command_ring_returns_typed_error_without_blocking() -> Outcome<()> {
        let (connection, _peer) = couple()?;
        let mut storage = vec![0_u8; 4096];
        let input_entry = InputConnection::new(Reception::new(&mut storage), false);
        let configuration = ConfigurationLoop { orders: 2, ..SMALL };
        let (event_loop, mut client) = LoopDbus::new(configuration, connection, &input_entry)?;
        let accessible_object = accessible_object()?;
        // The loop is not running yet: the orders pile up in the ring.
        let first_element = ping(&mut client, &accessible_object, 1, None)?;
        ping(&mut client, &accessible_object, 2, None)?;
        assert_ring_is_full(&mut client, &accessible_object, first_element);
        assert_eq!(client.requests_in_flight(), 2, "el rechazo no ocupa ranura");

        // When the loop runs, the ring empties and sending works again.
        let threadlet = thread::spawn(move || event_loop.execute(&mut |_| {}));
        insist(|| ping(&mut client, &accessible_object, 3, None))?;
        insist(|| client.shut())?;
        assert_eq!(
            threadlet.join().map_err(|_| "pánico en el lazo")??,
            ReasonEnd::Stopped
        );
        let mut collected_items = collect_until_the_shutdown(&mut client)?;
        collected_items.sort_unstable_by_key(|(context, _)| *context);
        assert_eq!(
            collected_items,
            [
                (1, EndRequest::ClosedState),
                (2, EndRequest::ClosedState),
                (3, EndRequest::ClosedState)
            ]
        );
        Ok(())
    }

    #[test]
    fn no_free_request_slots_return_typed_error_and_recover_after_completion() -> Outcome<()> {
        let (connection, _peer) = couple()?;
        let mut storage = vec![0_u8; 4096];
        let input_entry = InputConnection::new(Reception::new(&mut storage), false);
        let configuration = ConfigurationLoop {
            requests: 2,
            ..SMALL
        };
        let (threadlet, mut client) =
            LoopDbus::fire(configuration, connection, &input_entry, |_| {})?;
        let accessible_object = accessible_object()?;
        // With no server, the deadline ends them.
        let deadline = Some(Duration::from_millis(30));
        let first_element = ping(&mut client, &accessible_object, 1, deadline)?;
        let second_element = ping(&mut client, &accessible_object, 2, deadline)?;
        assert!(matches!(
            ping(&mut client, &accessible_object, 3, deadline),
            Err(ErrorLoop::RequestsInFlight)
        ));
        let mut collected_items = gather(&mut client, 2)?;
        collected_items.sort_unstable_by_key(|(context, _)| *context);
        assert_eq!(
            collected_items,
            [(1, EndRequest::Deadline), (2, EndRequest::Deadline)]
        );
        assert_eq!(client.requests_in_flight(), 0);
        let new_item = ping(&mut client, &accessible_object, 4, deadline)?;
        // whichever slot it takes, it does not repeat the serial that the slot had
        for former in [first_element, second_element] {
            assert_ne!(new_item, former, "la ranura reutilizada tiene otro serial");
        }
        assert_eq!(gather(&mut client, 1)?, [(4, EndRequest::Deadline)]);
        client.shut()?;
        assert_eq!(threadlet.wait_until_ready()?, ReasonEnd::Stopped);
        Ok(())
    }

    fn prepare_two_results(
        client: &mut ClientLoop,
        peer: &mut UnixStream,
        accessible_object: &ObjectDiagnostic<'_>,
    ) -> Outcome<IdentifierRequest> {
        let first_element = ping(client, accessible_object, 1, None)?;
        let serial_first = serial_of_the_call(peer)?;
        ping(client, accessible_object, 2, None)?;
        let serial_second = serial_of_the_call(peer)?;
        peer.write_all(&super::common::return_with_array_of_bytes(
            serial_first,
            7,
            0,
        ))?;
        peer.write_all(&super::common::return_with_array_of_bytes(
            serial_second,
            8,
            0,
        ))?;
        Ok(first_element)
    }

    fn collect_context(client: &mut ClientLoop, context: u64) -> Outcome<EndRequest> {
        let upper_bound = Instant::now() + TIMEOUT;
        let mut outcome = None;
        while outcome.is_none() {
            client.collect_if(
                |c| c == context,
                |end_point| outcome = Some(end_point.end_point()),
            );
            if outcome.is_none() && !client.wait_results(upper_bound)? {
                return Err("faltó el resultado".into());
            }
        }
        outcome.ok_or_else(|| "faltó el resultado".into())
    }

    #[test]
    fn collects_contexts_in_reverse_completion_order() -> Outcome<()> {
        let (connection, mut peer) = couple()?;
        let mut storage = vec![0_u8; 4096];
        let input_entry = InputConnection::new(Reception::new(&mut storage), false);
        let (threadlet, mut client) = LoopDbus::fire(SMALL, connection, &input_entry, |_| {})?;
        prepare_two_results(&mut client, &mut peer, &accessible_object()?)?;
        assert_eq!(collect_context(&mut client, 2)?, EndRequest::Response);
        assert_eq!(collect_context(&mut client, 1)?, EndRequest::Response);
        client.shut()?;
        assert_eq!(threadlet.wait_until_ready()?, ReasonEnd::Stopped);
        Ok(())
    }

    #[test]
    fn dropping_deferred_result_releases_its_slot() -> Outcome<()> {
        let (connection, mut peer) = couple()?;
        let mut storage = vec![0_u8; 4096];
        let input_entry = InputConnection::new(Reception::new(&mut storage), false);
        let configuration = ConfigurationLoop {
            requests: 2,
            ..SMALL
        };
        let (threadlet, mut client) =
            LoopDbus::fire(configuration, connection, &input_entry, |_| {})?;
        let accessible_object = accessible_object()?;
        let abandoned = prepare_two_results(&mut client, &mut peer, &accessible_object)?;
        assert_eq!(collect_context(&mut client, 2)?, EndRequest::Response);
        client.abandon(abandoned);
        assert_eq!(client.requests_in_flight(), 0);
        let new_item = ping(&mut client, &accessible_object, 3, None)?;
        assert_ne!(new_item, abandoned);
        client.shut()?;
        assert_eq!(threadlet.wait_until_ready()?, ReasonEnd::Stopped);
        assert_eq!(
            collect_until_the_shutdown(&mut client)?,
            [(3, EndRequest::ClosedState)]
        );
        Ok(())
    }

    #[test]
    fn oversized_call_is_rejected_without_using_slot() -> Outcome<()> {
        let (connection, _peer) = couple()?;
        let mut storage = vec![0_u8; 4096];
        let input_entry = InputConnection::new(Reception::new(&mut storage), false);
        let configuration = ConfigurationLoop {
            bytes_message: 128,
            bytes_output: 128,
            ..SMALL
        };
        let (threadlet, mut client) =
            LoopDbus::fire(configuration, connection, &input_entry, |_| {})?;
        let length = format!("org.blindtext.{}", "Largo".repeat(40));
        let large = ObjectDiagnostic {
            destination: Some(&length),
            path: DirectoryPath::new(b"/org/blindtext")?,
        };
        assert!(matches!(
            ping(&mut client, &large, 1, None),
            Err(ErrorLoop::CallLarge)
        ));
        assert_eq!(client.requests_in_flight(), 0);
        // The same client keeps serving calls that do fit.
        let small_item = ObjectDiagnostic {
            destination: None,
            path: DirectoryPath::new(b"/a")?,
        };
        ping(&mut client, &small_item, 2, Some(Duration::from_millis(20)))?;
        assert_eq!(gather(&mut client, 1)?, [(2, EndRequest::Deadline)]);
        client.shut()?;
        assert_eq!(threadlet.wait_until_ready()?, ReasonEnd::Stopped);
        Ok(())
    }

    #[test]
    fn stop_fails_pending_requests_and_rejects_new_ones() -> Outcome<()> {
        let (connection, peer) = couple()?;
        let mut storage = vec![0_u8; 4096];
        let input_entry = InputConnection::new(Reception::new(&mut storage), false);
        let (threadlet, mut client, turns) = fire_watched(connection, &input_entry)?;
        let accessible_object = accessible_object()?;
        // The other end never answers, and the requests have no deadline.
        for context in 0..3 {
            ping(&mut client, &accessible_object, context, None)?;
        }
        wait_asleep(&turns)?;
        let (ended, _peer) = within(peer, move || {
            threadlet.halt()?;
            threadlet.wait_until_ready()
        })?;
        assert_eq!(ended?, ReasonEnd::Stopped);
        let mut collected_items = collect_until_the_shutdown(&mut client)?;
        collected_items.sort_unstable_by_key(|(context, _)| *context);
        assert_eq!(
            collected_items,
            [
                (0, EndRequest::ClosedState),
                (1, EndRequest::ClosedState),
                (2, EndRequest::ClosedState)
            ]
        );
        assert!(matches!(
            ping(&mut client, &accessible_object, 9, None),
            Err(ErrorLoop::ClosedState)
        ));
        Ok(())
    }

    #[test]
    fn dropping_thread_or_client_stops_event_loop() -> Outcome<()> {
        let (connection, peer) = couple()?;
        let mut storage = vec![0_u8; 4096];
        let input_entry = InputConnection::new(Reception::new(&mut storage), false);
        let (threadlet, mut client, turns) = fire_watched(connection, &input_entry)?;
        let accessible_object = accessible_object()?;
        // Dropping the thread stops it and waits for it: no thread is left alive.
        wait_asleep(&turns)?;
        within(peer, move || drop(threadlet))?;
        assert!(matches!(
            ping(&mut client, &accessible_object, 1, None),
            Err(ErrorLoop::ClosedState)
        ));

        let (connection, peer) = couple()?;
        let (threadlet, client, turns) = fire_watched(connection, &input_entry)?;
        wait_asleep(&turns)?;
        // With no client, nobody collects results: the loop ends on its own.
        let (ended, _peer) = within(peer, move || {
            drop(client);
            threadlet.wait_until_ready()
        })?;
        assert_eq!(ended?, ReasonEnd::Stopped);
        Ok(())
    }

    #[test]
    fn cancellation_returns_cancelled_request_and_frees_its_slot() -> Outcome<()> {
        let (connection, _peer) = couple()?;
        let mut storage = vec![0_u8; 4096];
        let input_entry = InputConnection::new(Reception::new(&mut storage), false);
        let configuration = ConfigurationLoop {
            requests: 1,
            ..SMALL
        };
        let (threadlet, mut client) =
            LoopDbus::fire(configuration, connection, &input_entry, |_| {})?;
        let accessible_object = accessible_object()?;
        let former = ping(&mut client, &accessible_object, 1, None)?;
        assert!(client.cancel(former)?);
        assert!(!client.cancel(former)?, "cancelar dos veces no hace nada");
        assert_eq!(gather(&mut client, 1)?, [(1, EndRequest::CancelledRequest)]);
        assert!(!client.cancel(former)?, "ya terminó");

        // The single slot is reused with another generation, and the old serial does not cancel it.
        let new_item = ping(&mut client, &accessible_object, 2, None)?;
        assert_ne!(new_item, former);
        assert!(!client.cancel(former)?);
        assert_eq!(client.requests_in_flight(), 1);
        threadlet.halt()?;
        assert_eq!(
            collect_until_the_shutdown(&mut client)?,
            [(2, EndRequest::ClosedState)]
        );
        Ok(())
    }

    #[test]
    fn signals_reach_caller_callback_on_bus_thread() -> Outcome<()> {
        let (connection, mut peer) = couple()?;
        let mut storage = vec![0_u8; 4096];
        let input_entry = InputConnection::new(Reception::new(&mut storage), false);
        let (alerts, receive_notice) = mpsc::channel::<(Option<String>, String)>();
        let (threadlet, mut client) =
            LoopDbus::fire(SMALL, connection, &input_entry, move |event_signal| {
                let member = event_signal
                    .masthead()
                    .data_fields
                    .member
                    .map_or_default(|member| {
                        String::from_utf8_lossy(StringValue::bytes(member)).into_owned()
                    });
                let _ = alerts.send((thread::current().name().map(str::to_owned), member));
            })?;
        let mut buffer_data = [0_u8; 256];
        let mut data_fields = DataFields::event_signal(
            DirectoryPath::new(b"/org/blindtext")?,
            "org.blindtext.Test",
            "Evento",
            MethodSignature::EMPTIES,
        );
        data_fields.sender = Some(StringValue::of_text(":1.1"));
        let bytes = WriterMessage::new(
            &mut buffer_data,
            OrderBytes::Small,
            (TypeMessage::Signal, Flags::default()),
            1,
            &data_fields,
        )?
        .complete()?;
        peer.write_all(bytes)?;
        let (object_name, member) = receive_notice.recv_timeout(TIMEOUT)?;
        assert_eq!(object_name.as_deref(), Some("hilo_bus"));
        assert_eq!(member, "Evento");
        client.shut()?;
        assert_eq!(threadlet.wait_until_ready()?, ReasonEnd::Stopped);
        Ok(())
    }

    /// The serial of the call that the loop wrote to the socket of the other end.
    fn serial_of_the_call(peer: &mut UnixStream) -> Outcome<u32> {
        peer.set_read_timeout(Some(TIMEOUT))?;
        super::common::read_call_serial(peer, Instant::now() + TIMEOUT)
    }

    // A call that arrives in two parts is the same call.
    #[test]
    fn a_call_split_in_two_reads_gives_its_serial() -> Outcome<()> {
        let mut buffer_data = [0_u8; 256];
        let call = accessible_object()?.ping(&mut buffer_data, OrderBytes::Small, 7)?;
        let (first, rest) = call.split_at(10);
        let mut parts = first.chain(rest);
        let serial = super::common::read_call_serial(&mut parts, Instant::now() + TIMEOUT)?;
        assert_eq!(serial, 7);
        Ok(())
    }

    /// A small `EventValue` signal, to check that signals still arrive.
    fn signal_event() -> Outcome<Vec<u8>> {
        let mut buffer_data = [0_u8; 256];
        let mut data_fields = DataFields::event_signal(
            DirectoryPath::new(b"/org/blindtext")?,
            "org.blindtext.Test",
            "Evento",
            MethodSignature::EMPTIES,
        );
        data_fields.sender = Some(StringValue::of_text(":1.1"));
        Ok(
            WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 1, &data_fields)?
                .complete()?
                .to_vec(),
        )
    }

    /// Starts the loop with a guard that counts loop turns, and records the turn of each signal.
    fn fire_counting_turns(
        connection: ConnectionUnix,
        input_entry: &InputConnection<'_>,
    ) -> Outcome<(ThreadLoop, ClientLoop, mpsc::Receiver<u64>)> {
        let turns = Arc::new(AtomicU64::new(0));
        let turns_guard = Arc::clone(&turns);
        let (seen, receive_seen) = mpsc::channel::<u64>();
        let (threadlet, client) = LoopDbus::launch_with_guard(
            SMALL,
            connection,
            input_entry,
            move |_| {
                let _ = seen.send(turns.load(Ordering::Relaxed));
            },
            move || {
                turns_guard.fetch_add(1, Ordering::Relaxed);
                (None, false)
            },
        )?;
        Ok((threadlet, client, receive_seen))
    }

    /// Collects the loop turn of each of `count` signals and returns the distinct turns.
    fn distinct_turns(receive_seen: &mpsc::Receiver<u64>, count: usize) -> Outcome<usize> {
        let mut turns = Vec::with_capacity(count);
        for _ in 0..count {
            turns.push(receive_seen.recv_timeout(TIMEOUT)?);
        }
        turns.dedup();
        Ok(turns.len())
    }

    #[test]
    fn queued_storm_is_delivered_in_one_wakeup() -> Outcome<()> {
        // 1,000 signals wait in the socket before the loop starts: far more than one read holds
        const STORM: usize = 1000;
        let (connection, mut peer) = couple()?;
        let storm = signal_event()?.repeat(STORM);
        assert!(storm.len() > 16 * SMALL.bytes_reception);
        peer.write_all(&storm)?;
        let mut storage = vec![0_u8; SMALL.bytes_reception];
        let input_entry = InputConnection::new(Reception::new(&mut storage), false);
        let (threadlet, mut client, receive_seen) = fire_counting_turns(connection, &input_entry)?;
        assert_eq!(distinct_turns(&receive_seen, STORM)?, 1);
        client.shut()?;
        assert_eq!(threadlet.wait_until_ready()?, ReasonEnd::Stopped);
        Ok(())
    }

    #[test]
    fn live_storm_delivers_many_signals_per_wakeup() -> Outcome<()> {
        // a writer sends 10,000 signals in writes of 100 while the loop runs
        const WRITES: usize = 100;
        const PER_WRITE: usize = 100;
        let (connection, mut peer) = couple()?;
        let chunk = signal_event()?.repeat(PER_WRITE);
        let mut storage = vec![0_u8; SMALL.bytes_reception];
        let input_entry = InputConnection::new(Reception::new(&mut storage), false);
        let (threadlet, mut client, receive_seen) = fire_counting_turns(connection, &input_entry)?;
        let writer = thread::spawn(move || -> std::io::Result<UnixStream> {
            for _ in 0..WRITES {
                peer.write_all(&chunk)?;
            }
            Ok(peer)
        });
        let wakeups = distinct_turns(&receive_seen, WRITES * PER_WRITE)?;
        let _peer = writer.join().map_err(|_| "the writer panicked")??;
        eprintln!(
            "live storm: {} signals in {wakeups} wakeups, {} per wakeup on average",
            WRITES * PER_WRITE,
            WRITES * PER_WRITE / wakeups
        );
        assert!(wakeups <= WRITES);
        client.shut()?;
        assert_eq!(threadlet.wait_until_ready()?, ReasonEnd::Stopped);
        Ok(())
    }

    /// Sends a ping and returns its serial once the other end has it.
    fn arrived_ping(client: &mut ClientLoop, peer: &mut UnixStream, context: u64) -> Outcome<u32> {
        ping(client, &accessible_object()?, context, None)?;
        serial_of_the_call(peer)
    }

    fn stop(client: &mut ClientLoop, threadlet: ThreadLoop) -> Outcome<()> {
        client.shut()?;
        assert_eq!(threadlet.wait_until_ready()?, ReasonEnd::Stopped);
        Ok(())
    }

    #[test]
    fn oversized_reply_is_drained_and_connection_remains_usable() -> Outcome<()> {
        // Regression: before, a message larger than the receive buffer cut the whole loop (on the
        // accessibility bus, the entire session and with it every event).
        let (connection, mut peer) = couple()?;
        let mut storage = vec![0_u8; SMALL.bytes_reception];
        let input_entry = InputConnection::new(Reception::new(&mut storage), false);
        let (alerts, receive_notice) = mpsc::channel::<()>();
        let (threadlet, mut client) = LoopDbus::fire(SMALL, connection, &input_entry, move |_| {
            let _ = alerts.send(());
        })?;

        // The reply weighs 25 times the receive buffer.
        let serial = arrived_ping(&mut client, &mut peer, 1)?;
        let large = super::common::return_with_array_of_bytes(serial, 7, 100_000);
        assert!(large.len() > 20 * SMALL.bytes_reception);
        // In pieces, so that the skip crosses many reads.
        large
            .chunks(3000)
            .try_for_each(|chunk| peer.write_all(chunk))?;
        assert_eq!(gather(&mut client, 1)?, [(1, EndRequest::OverLimit)]);

        // A signal that follows the skipped message arrives intact.
        peer.write_all(&signal_event()?)?;
        receive_notice.recv_timeout(TIMEOUT)?;

        // And a new request on the same connection is answered normally.
        let serial = arrived_ping(&mut client, &mut peer, 2)?;
        peer.write_all(&super::common::return_with_array_of_bytes(serial, 8, 0))?;
        assert_eq!(gather(&mut client, 1)?, [(2, EndRequest::Response)]);

        stop(&mut client, threadlet)
    }

    #[test]
    fn overlong_reply_does_not_discard_adjacent_messages() -> Outcome<()> {
        let (connection, mut peer) = couple()?;
        let mut storage = vec![0_u8; SMALL.bytes_reception];
        let input_entry = InputConnection::new(Reception::new(&mut storage), false);
        let (threadlet, mut client) = LoopDbus::fire(SMALL, connection, &input_entry, |_| {})?;
        let first_element = arrived_ping(&mut client, &mut peer, 1)?;
        let second_item = arrived_ping(&mut client, &mut peer, 2)?;
        let third = arrived_ping(&mut client, &mut peer, 3)?;
        // Small reply, oversized reply and small reply, all in a single send.
        let mut audio_stream = super::common::return_with_array_of_bytes(first_element, 7, 0);
        audio_stream.extend(super::common::return_with_array_of_bytes(
            second_item,
            8,
            50_000,
        ));
        audio_stream.extend(super::common::return_with_array_of_bytes(third, 9, 0));
        peer.write_all(&audio_stream)?;
        let mut collected_items = gather(&mut client, 3)?;
        collected_items.sort_unstable_by_key(|(context, _)| *context);
        assert_eq!(
            collected_items,
            [
                (1, EndRequest::Response),
                (2, EndRequest::OverLimit),
                (3, EndRequest::Response)
            ]
        );
        stop(&mut client, threadlet)
    }

    #[test]
    fn oversized_dbus_message_closes_connection() -> Outcome<()> {
        let (connection, mut peer) = couple()?;
        let mut storage = vec![0_u8; SMALL.bytes_reception];
        let input_entry = InputConnection::new(Reception::new(&mut storage), false);
        let (threadlet, mut client) = LoopDbus::fire(SMALL, connection, &input_entry, |_| {})?;
        let accessible_object = accessible_object()?;
        ping(&mut client, &accessible_object, 1, None)?;
        let serial = serial_of_the_call(&mut peer)?;
        // The declared body exceeds 128 MiB: it is not skipped, it is cut.
        let mut invalid_value = super::common::return_with_array_of_bytes(serial, 7, 0);
        invalid_value[4..8].copy_from_slice(&(1_u32 << 27).to_le_bytes());
        peer.write_all(&invalid_value[..32])?;
        assert_eq!(
            collect_until_the_shutdown(&mut client)?,
            [(1, EndRequest::ClosedState)]
        );
        assert!(threadlet.wait_until_ready().is_err());
        Ok(())
    }

    #[test]
    fn invalid_configuration_is_rejected_before_creation() -> Outcome<()> {
        let (connection, _peer) = couple()?;
        let mut storage = vec![0_u8; 4096];
        let input_entry = InputConnection::new(Reception::new(&mut storage), false);
        let unacceptable = [
            ConfigurationLoop {
                requests: 0,
                ..SMALL
            },
            ConfigurationLoop { orders: 0, ..SMALL },
            ConfigurationLoop {
                bytes_output: SMALL.bytes_message - 1,
                ..SMALL
            },
            ConfigurationLoop {
                bytes_reception: 0,
                ..SMALL
            },
            ConfigurationLoop {
                bytes_reception: 1,
                ..SMALL
            },
            ConfigurationLoop {
                bytes_reception: 15,
                ..SMALL
            },
        ];
        let mut connection = Some(connection);
        for configuration in unacceptable {
            let Some(taken) = connection.take() else {
                break;
            };
            let outcome = LoopDbus::new(configuration, taken, &input_entry);
            assert!(matches!(
                outcome.err(),
                Some(ErrorLoop::ConfigurationInvalidates)
            ));
            connection = Some(couple()?.0);
        }
        // the fixed header is enough to skip any message
        let least = ConfigurationLoop {
            bytes_reception: 16,
            ..SMALL
        };
        assert!(LoopDbus::new(least, couple()?.0, &input_entry).is_ok());
        Ok(())
    }

    // What was left of the authentication has to fit in the reception of the loop.
    #[test]
    fn leftovers_of_the_authentication_need_their_room() -> Outcome<()> {
        let mut storage = vec![0_u8; 4096];
        let mut reception = Reception::new(&mut storage);
        let left = super::common::signal_state_changed(OrderBytes::Small);
        reception.attach(&left)?;
        let input_entry = InputConnection::new(reception, false);
        assert_eq!(input_entry.bytes_pending().len(), left.len());
        for (bytes_reception, fits) in [(left.len() - 1, false), (left.len(), true)] {
            let (connection, _peer) = couple()?;
            let configuration = ConfigurationLoop {
                bytes_reception,
                ..SMALL
            };
            let outcome = LoopDbus::new(configuration, connection, &input_entry);
            assert_eq!(outcome.is_ok(), fits);
            assert!(matches!(
                outcome.err(),
                None | Some(ErrorLoop::ConfigurationInvalidates)
            ));
        }
        Ok(())
    }
}
