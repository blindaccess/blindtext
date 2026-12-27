//! Allocation test for the decoder: the allocator is the one the system link allows.

#![forbid(unsafe_code)]

mod common;

use ffi_linux::{AllocatorCounter, count_reservations};
use infrastructure_dbus::{
    DataFields, DirectoryPath, ErrorOwner, MessageText, MethodSignature, OrderBytes, Reception,
    RequestBus, StringValue, decode_change_owner,
};
use std::hint::black_box;

#[global_allocator]
static ALLOCATOR: AllocatorCounter = AllocatorCounter;

#[test]
fn counter_detects_reservations_on_measured_thread() {
    let (_, reservations) = count_reservations(|| {
        let mut bytes = vec![0_u8; 4096];
        bytes.resize(8192, 1);
        black_box(bytes)
    });
    assert!(
        reservations >= 2,
        "el control debe detectar reserva y ampliación"
    );
}

#[test]
fn decodes_and_traverses_event_and_cache_without_allocations() {
    for order in [OrderBytes::Small, OrderBytes::Large] {
        let input_event = common::signal_state_changed(order);
        let cache = common::response_get_items(order);
        for project_data in [&input_event, &cache] {
            let (outcome, reservations) = count_reservations(|| {
                let correspondence = MessageText::decode_message(black_box(project_data))?;
                let mut quantity = 0;
                for input_value in correspondence.input_values() {
                    quantity += common::traversal::traverse(input_value?)?;
                }
                Ok::<_, infrastructure_dbus::ErrorCable>(quantity)
            });
            assert!(outcome.unwrap() > 0);
            assert_eq!(reservations, 0);
        }
    }
}

#[test]
fn receiving_fragments_and_skipping_event_does_not_allocate() {
    let project_data = common::signal_state_changed(OrderBytes::Small);
    let mut storage = [0_u8; 1024];
    let (outcome, reservations) = count_reservations(|| {
        let mut reception = Reception::new_instance(&mut storage);
        for byte in project_data.chunks(1) {
            reception.attach(byte)?;
        }
        let correspondence = MessageText::decode_message(reception.first_message()?.unwrap())
            .map_err(infrastructure_dbus::ErrorReception::from)?;
        let mut input_values = correspondence.input_values();
        while let Some(jump) = input_values.bypass() {
            jump.map_err(infrastructure_dbus::ErrorReception::from)?;
        }
        reception.consume_first_message()?;
        Ok::<_, infrastructure_dbus::ErrorReception>(reception.long_accumulated())
    });
    assert_eq!(outcome.unwrap(), 0);
    assert_eq!(reservations, 0);
}

/// `NameOwnerChanged` signal built with the writer; serves as input for the decoder.
fn change_of_owner(
    signature: &[u8],
    strings: &[&str],
) -> Result<Vec<u8>, infrastructure_dbus::ErrorCable> {
    let mut buffer_data = [0_u8; 256];
    let mut data_fields = DataFields::event_signal(
        DirectoryPath::new_instance(b"/org/freedesktop/DBus")?,
        "org.freedesktop.DBus",
        "NameOwnerChanged",
        MethodSignature::new_instance(signature)?,
    );
    data_fields.sender = Some(StringValue::of_text("org.freedesktop.DBus"));
    let mut correspondence = infrastructure_dbus::WriterMessage::event_signal(
        &mut buffer_data,
        OrderBytes::Small,
        1,
        &data_fields,
    )?;
    for string in strings {
        correspondence.message_body().write_string(string)?;
    }
    Ok(correspondence.complete()?.to_vec())
}

#[test]
fn decoding_owner_change_does_not_allocate() {
    let bytes = change_of_owner(b"sss", &["org.example.Servicio", ":1.2", ""]).unwrap();
    let (change_event, reservations) = count_reservations(|| {
        let correspondence = MessageText::decode_message(black_box(&bytes))?;
        decode_change_owner(&correspondence)
            .map_err(|_| infrastructure_dbus::ErrorCable::SerialZero)
    });
    let change_event = change_event.unwrap().unwrap();
    assert_eq!(change_event.object_name, "org.example.Servicio");
    assert_eq!(change_event.owner_new, "");
    assert_eq!(reservations, 0);
}

#[test]
fn owner_change_errors_do_not_reserve() {
    let signature_bad = change_of_owner(b"ss", &["a.b", ":1.2"]).unwrap();
    let remaining_excess = change_of_owner(b"sss", &["a.b", ":1.2", ":1.3", "extra"]).unwrap();
    let (results, reservations) = count_reservations(|| {
        [&signature_bad, &remaining_excess].map(|bytes| {
            let correspondence = MessageText::decode_message(black_box(bytes.as_slice())).unwrap();
            decode_change_owner(&correspondence)
        })
    });
    assert_eq!(results[0], Err(ErrorOwner::SignatureInvalidates));
    assert!(matches!(results[1], Err(ErrorOwner::DataLeftovers { .. })));
    assert_eq!(reservations, 0);
}

#[test]
fn writing_messages_to_foreign_buffer_does_not_allocate() {
    let mut buffer_data = [0_u8; 512];
    let (outcome, reservations) = count_reservations(|| {
        let mut data_fields = DataFields::event_signal(
            DirectoryPath::new_instance(b"/org/blindtext")?,
            "org.blindtext.Interface",
            "Evento",
            MethodSignature::new_instance(b"su")?,
        );
        data_fields.sender = Some(StringValue::of_text(":1.7"));
        let mut correspondence = infrastructure_dbus::WriterMessage::event_signal(
            &mut buffer_data,
            OrderBytes::Large,
            9,
            &data_fields,
        )?;
        correspondence.message_body().write_string("texto")?;
        correspondence.message_body().write_u32(5)?;
        Ok::<_, infrastructure_dbus::ErrorCable>(correspondence.complete()?.len())
    });
    assert!(outcome.unwrap() > 16);
    assert_eq!(reservations, 0);

    let mut buffer_data = [0_u8; 512];
    let (length, reservations) = count_reservations(|| {
        RequestBus::RequestName("org.example.Servicio", 4)
            .author(&mut buffer_data, OrderBytes::Small, 3)
            .map(<[u8]>::len)
    });
    assert!(length.unwrap() > 16);
    assert_eq!(reservations, 0);
}

#[test]
fn invalid_or_oversized_message_is_not_reserved() {
    let mut compact_object = [0_u8; 8];
    let mut buffer_data = [0_u8; 256];
    let (faults, reservations) = count_reservations(|| {
        [
            RequestBus::Hello
                .author(&mut compact_object, OrderBytes::Small, 1)
                .err(),
            RequestBus::Hello
                .author(&mut buffer_data, OrderBytes::Small, 0)
                .err(),
            RequestBus::AddMatch("regla")
                .author(&mut buffer_data, OrderBytes::Small, 0)
                .err(),
        ]
    });
    assert!(faults.iter().all(Option::is_some));
    assert_eq!(reservations, 0);
}

#[test]
fn decoding_invalid_messages_does_not_allocate() {
    let valid_state = common::signal_state_changed(OrderBytes::Small);
    let mut with_order_bad = valid_state.clone();
    with_order_bad[0] = b'x';
    let mut with_type_zero = valid_state.clone();
    with_type_zero[1] = 0;
    let mut with_version_2 = valid_state.clone();
    with_version_2[3] = 2;
    let mut with_serial_zero = valid_state.clone();
    with_serial_zero[8..12].fill(0);
    let mut with_body_giant = valid_state.clone();
    with_body_giant[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    let mut with_fields_giants = valid_state.clone();
    with_fields_giants[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
    let mut with_body_broken = valid_state.clone();
    // The signature of the body's variant becomes a code that does not exist.
    let item_position = with_body_broken.len() - 80;
    with_body_broken[item_position..item_position + 3].fill(b'!');
    let truncated_value = valid_state[..valid_state.len() - 1].to_vec();
    let messages = [
        with_order_bad,
        with_type_zero,
        with_version_2,
        with_serial_zero,
        with_body_giant,
        with_fields_giants,
        with_body_broken,
        truncated_value,
        Vec::new(),
    ];

    let (declined_values, reservations) = count_reservations(|| {
        let mut declined_values = 0_usize;
        for bytes in &messages {
            let Ok(correspondence) = MessageText::decode_message(black_box(bytes)) else {
                declined_values += 1;
                continue;
            };
            for input_value in correspondence.input_values() {
                if input_value.and_then(common::traversal::traverse).is_err() {
                    declined_values += 1;
                    break;
                }
            }
        }
        declined_values
    });
    assert_eq!(declined_values, messages.len());
    assert_eq!(reservations, 0);
}

#[test]
fn rejects_oversized_message_on_receive_without_reserving() {
    let mut masthead = [b'l', 1, 0, 1, 0, 0, 0, 8, 1, 0, 0, 0, 0, 0, 0, 0];
    masthead[4..8].copy_from_slice(&(1_u32 << 27).to_le_bytes());
    let mut storage = [0_u8; 64];
    let (outcome, reservations) = count_reservations(|| {
        let mut reception = Reception::new_instance(&mut storage);
        reception.attach(black_box(&masthead))
    });
    assert!(outcome.is_err());
    assert_eq!(reservations, 0);
}

#[cfg(target_os = "linux")]
mod sockets {
    use std::hint::black_box;
    use std::os::fd::{AsFd, OwnedFd};
    use std::os::unix::net::UnixStream;
    use std::time::{Duration, Instant};

    use ffi_linux::{
        InterestSocket, MAX_DESCRIPTORS_SENT, count_reservations, receive_bytes,
        receive_descriptors, send_bytes, send_with_descriptors, wait_socket,
    };

    fn couple() -> std::io::Result<(UnixStream, UnixStream)> {
        let (one, two) = UnixStream::pair()?;
        one.set_nonblocking(true)?;
        two.set_nonblocking(true)?;
        Ok((one, two))
    }

    /// The errno as a `std` error, without reserving: the system code goes inside the value.
    macro_rules! error_of_system {
        ($errno:expr) => {
            std::io::Error::from_raw_os_error($errno.raw_os_error())
        };
    }

    #[test]
    fn send_wait_and_receive_bytes_without_allocation() {
        let (reader, output_writer) = couple().unwrap();
        let mut project_data = [0_u8; 16];
        let upper_bound = Instant::now() + Duration::from_secs(2);
        let (outcome, reservations) = count_reservations(|| {
            let delivered_items = send_bytes(output_writer.as_fd(), black_box(b"hola"))
                .map_err(|errno| error_of_system!(errno))?;
            wait_socket(reader.as_fd(), InterestSocket::Reading, upper_bound)
                .map_err(|errno| error_of_system!(errno))?;
            let incoming = receive_bytes(reader.as_fd(), &mut project_data)
                .map_err(|errno| error_of_system!(errno))?;
            Ok::<_, std::io::Error>((delivered_items, incoming))
        });
        assert_eq!(outcome.unwrap(), (4, 4));
        assert_eq!(&project_data[..4], b"hola");
        assert_eq!(reservations, 0);
    }

    #[test]
    fn expired_wait_and_empty_receive_do_not_reserve() {
        let (reader, _writer) = couple().unwrap();
        let mut project_data = [0_u8; 4];
        let (faults, reservations) = count_reservations(|| {
            (
                wait_socket(reader.as_fd(), InterestSocket::Reading, Instant::now()).err(),
                receive_bytes(reader.as_fd(), &mut project_data).err(),
            )
        });
        assert_eq!(
            faults.0.map(|errno| error_of_system!(errno).kind()),
            Some(std::io::ErrorKind::TimedOut)
        );
        assert_eq!(
            faults.1.map(|errno| error_of_system!(errno).kind()),
            Some(std::io::ErrorKind::WouldBlock)
        );
        assert_eq!(reservations, 0);
    }

    #[test]
    fn descriptor_receive_does_not_reserve_with_or_without_descriptor_loss() {
        let (receiver, emitter) = couple().unwrap();
        let source_object = std::fs::File::open("/dev/null").unwrap();
        send_with_descriptors(emitter.as_fd(), b"con fd", &[source_object.as_fd()]).unwrap();
        let seventy: Vec<_> = (0..70).map(|_| source_object.as_fd()).collect();
        assert!(seventy.len() <= MAX_DESCRIPTORS_SENT);
        send_with_descriptors(emitter.as_fd(), b"perdidos", &seventy).unwrap();
        send_bytes(emitter.as_fd(), b"sin fd").unwrap();

        let mut project_data = [0_u8; 32];
        let mut output_result: [Option<OwnedFd>; 4] = [None, None, None, None];
        let (results, reservations) = count_reservations(|| {
            let one = receive_descriptors(receiver.as_fd(), &mut project_data, &mut output_result);
            let two = receive_descriptors(receiver.as_fd(), &mut project_data, &mut output_result);
            let three =
                receive_descriptors(receiver.as_fd(), &mut project_data, &mut output_result);
            [one, two, three]
        });
        let [one, two, three] = results.map(Result::unwrap);
        assert_eq!(
            (one.bytes, one.descriptors, one.descriptors_lost),
            (6, 1, false)
        );
        assert_eq!(
            (two.bytes, two.descriptors, two.descriptors_lost),
            (8, 0, true)
        );
        assert_eq!(
            (three.bytes, three.descriptors, three.descriptors_lost),
            (6, 0, false)
        );
        assert_eq!(reservations, 0);
    }

    #[test]
    fn production_message_read_and_delivery_with_fds_does_not_reserve() {
        use std::os::unix::net::UnixListener;

        use infrastructure_dbus::{
            ConnectionUnix, DataFields, DirectoryPath, Flags, InputConnection, MethodSignature,
            OrderBytes, Reading, Reception, TypeMessage, WriterMessage,
        };

        let file_path = std::env::temp_dir().join(format!(
            "blindtext-sin-reservas-{}.sock",
            std::process::id()
        ));
        let server = UnixListener::bind(&file_path).unwrap();
        let direction_value = format!("unix:path={}", file_path.display());
        let mut connection = ConnectionUnix::establish_connection(
            &direction_value,
            Instant::now() + Duration::from_secs(2),
        )
        .unwrap();
        let (peer, _) = server.accept().unwrap();
        assert!(connection.confirm_connection().unwrap());
        std::fs::remove_file(&file_path).unwrap();

        let mut buffer_data = [0_u8; 256];
        let mut data_fields = DataFields::call_method(
            Some("org.blindtext.Destination"),
            DirectoryPath::new_instance(b"/org/blindtext").unwrap(),
            "org.blindtext.Interface",
            "Pasar",
            MethodSignature::new_instance(b"h").unwrap(),
        );
        data_fields.descriptors = Some(1);
        let mut output_writer = WriterMessage::new_item(
            &mut buffer_data,
            OrderBytes::Small,
            TypeMessage::CallMethod,
            Flags::WITHOUT_RESPONSE,
            1,
            &data_fields,
        )
        .unwrap();
        output_writer.message_body().write_descriptor(0).unwrap();
        let correspondence = output_writer.complete().unwrap();
        let source_object = std::fs::File::open("/dev/null").unwrap();
        send_with_descriptors(peer.as_fd(), correspondence, &[source_object.as_fd()]).unwrap();

        let mut storage = [0_u8; 512];
        let mut input_entry =
            InputConnection::new_instance(Reception::new_instance(&mut storage), true);
        let mut output_result: [Option<OwnedFd>; 1] = [None];
        let (outcome, reservations) = count_reservations(|| {
            let reading = input_entry.read_from(&connection);
            let serial = input_entry.with_first_message(&mut output_result, |correspondence| {
                correspondence.masthead().fixed.serial
            });
            (reading, serial)
        });
        assert!(matches!(outcome.0, Ok(Reading::Bytes(_))));
        assert_eq!(outcome.1.unwrap(), Some(1));
        assert!(output_result[0].is_some());
        assert_eq!(reservations, 0);
    }
}

/// The normal path of a request in the loop: send, receive a signal and the reply, match them and
/// deliver the result. The client and the loop each run on their own thread, measured separately,
/// against a fake server in a third one.
#[cfg(target_os = "linux")]
mod event_loop {
    use std::error::Error;
    use std::io::{Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use ffi_linux::count_reservations;
    use infrastructure_dbus::{
        ConfigurationLoop, ConnectionUnix, DataFields, DirectoryPath, EndRequest, Flags,
        InputConnection, LoopDbus, MessageText, MethodSignature, ObjectDiagnostic, OrderBytes,
        ReasonEnd, Reception, StringValue, TypeMessage, WriterMessage,
    };

    /// Reads the call, unless the loop closes without sending it.
    fn serial_of_the_call(peer: &mut UnixStream) -> Result<u32, Box<dyn Error + Send + Sync>> {
        peer.set_read_timeout(Some(Duration::from_secs(10)))?;
        let mut storage = [0_u8; 1024];
        let mut reception = Reception::new_instance(&mut storage);
        loop {
            let count = peer.read(reception.space_free())?;
            if count == 0 {
                return Err("the loop closed without sending the call".into());
            }
            reception.confirm(count)?;
            if let Some(bytes) = reception.first_message()? {
                return Ok(MessageText::decode_message(bytes)?.masthead().fixed.serial);
            }
        }
    }

    /// Fake server: reads the call, sends a signal and then the reply, and waits for the close.
    fn manage(mut couple: UnixStream) -> Result<(), Box<dyn Error + Send + Sync>> {
        let serial = serial_of_the_call(&mut couple)?;
        let mut buffer_data = [0_u8; 512];
        let mut event_signal = DataFields::event_signal(
            DirectoryPath::new_instance(b"/org/blindtext")?,
            "org.blindtext.Test",
            "Evento",
            MethodSignature::EMPTIES,
        );
        event_signal.sender = Some(StringValue::of_text(":1.1"));
        let bytes = WriterMessage::new_item(
            &mut buffer_data,
            OrderBytes::Small,
            TypeMessage::Signal,
            Flags::default(),
            1,
            &event_signal,
        )?
        .complete()?;
        couple.write_all(bytes)?;
        let response = DataFields {
            serial_response: Some(serial),
            signature: Some(MethodSignature::EMPTIES),
            ..DataFields::default()
        };
        let bytes = WriterMessage::new_item(
            &mut buffer_data,
            OrderBytes::Small,
            TypeMessage::ReturnMethod,
            Flags::default(),
            2,
            &response,
        )?
        .complete()?;
        couple.write_all(bytes)?;
        // The socket stays open until the loop stops and closes it.
        let mut remainder = [0_u8; 64];
        while couple.read(&mut remainder)? > 0 {}
        Ok(())
    }

    #[test]
    fn signal_reply_request_reserves_neither_thread() {
        let file_path =
            std::env::temp_dir().join(format!("blindtext-sinres-{}.sock", std::process::id()));
        let server = UnixListener::bind(&file_path).unwrap();
        let direction_value = format!("unix:path={}", file_path.display());
        let mut connection = ConnectionUnix::establish_connection(
            &direction_value,
            Instant::now() + Duration::from_secs(2),
        )
        .unwrap();
        let (couple, _) = server.accept().unwrap();
        assert!(connection.confirm_connection().unwrap());
        std::fs::remove_file(&file_path).unwrap();

        let false_value = thread::spawn(move || manage(couple));

        // Everything that reserves memory is created before measuring.
        let mut storage = [0_u8; 1024];
        let input_entry =
            InputConnection::new_instance(Reception::new_instance(&mut storage), false);
        let (event_loop, mut client) =
            LoopDbus::new_item(ConfigurationLoop::default(), connection, &input_entry).unwrap();
        let accessible_object = ObjectDiagnostic {
            destination: Some("org.freedesktop.DBus"),
            file_path: DirectoryPath::new_instance(b"/org/freedesktop/DBus").unwrap(),
        };
        let signals = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&signals);
        // The loop is measured whole, on its own thread.
        let thread_loop = thread::spawn(move || {
            count_reservations(|| {
                event_loop.execute(&mut |_| {
                    counter.fetch_add(1, Ordering::Relaxed);
                })
            })
        });

        let ((delivered_message, end_point), reservations_client) = count_reservations(|| {
            let delivered_message = client
                .send_request(1, Some(Duration::from_secs(5)), |buffer_data, serial| {
                    accessible_object
                        .ping(buffer_data, OrderBytes::Small, serial)
                        .map(<[u8]>::len)
                })
                .is_ok();
            let upper_bound = Instant::now() + Duration::from_secs(5);
            let mut end_point = None;
            loop {
                let pickup = client
                    .gather(|completed_record| end_point = Some(completed_record.end_point()));
                if end_point.is_some() || pickup.closed_item {
                    break;
                }
                if !client.wait_results(upper_bound).unwrap_or(false) {
                    break;
                }
            }
            (client.shut().is_ok() && delivered_message, end_point)
        });
        let (reason_code, reservations_loop) = thread_loop.join().unwrap();
        assert!(delivered_message);
        false_value.join().unwrap().unwrap();
        assert_eq!(end_point, Some(EndRequest::Response));
        assert_eq!(reason_code.ok(), Some(ReasonEnd::Stopped));
        assert_eq!(signals.load(Ordering::Relaxed), 1);
        assert_eq!(reservations_client, 0, "el cliente no reserva");
        assert_eq!(reservations_loop, 0, "el lazo no reserva");
    }
}
