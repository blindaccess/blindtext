//! Conversations with a server that answers in pieces, late, badly or not at all.

use std::error::Error;
use std::io::{self, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::thread;
use std::time::{Duration, Instant};

use tempfile::TempDir;

use crate::connection::ConnectionUnix;
use crate::direction_value::unix_path_address;
use crate::masthead::LONG_HEADER_FIXED;
use crate::reception::{Reception, StateReception};

use super::{ErrorAuthenticationConnection, authenticate_connection};

const GREETING: &[u8] = b"\0AUTH EXTERNAL 31303030\r\n";

// The folder goes away with the test, also when it fails.
fn create_server() -> io::Result<(UnixListener, TempDir, String)> {
    let folder = tempfile::tempdir()?;
    let socket_path = folder.path().join("authentication.sock");
    let server = UnixListener::bind(&socket_path)?;
    let direction_value = unix_path_address(&socket_path);
    Ok((server, folder, direction_value))
}

fn establish_connection(direction_value: &str) -> Result<ConnectionUnix, Box<dyn Error>> {
    Ok(ConnectionUnix::establish_connection(
        direction_value,
        Instant::now() + Duration::from_secs(3),
    )?)
}

fn read_greeting(stream: &mut UnixStream) -> io::Result<()> {
    let mut delivered_value = [0_u8; GREETING.len()];
    stream.read_exact(&mut delivered_value)?;
    if delivered_value.as_slice() == GREETING {
        Ok(())
    } else {
        Err(io::Error::other("el saludo no coincide"))
    }
}

fn read_text_line(stream: &mut UnixStream, output_result: &mut [u8]) -> io::Result<usize> {
    let mut length = 0_usize;
    loop {
        let end_point = length.saturating_add(1);
        let byte = output_result
            .get_mut(length..end_point)
            .ok_or_else(|| io::Error::other("la línea del cliente es demasiado larga"))?;
        if stream.read(byte)? == 0 {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }
        length = end_point;
        if length >= 2 && output_result.get(length.saturating_sub(2)..length) == Some(&b"\r\n"[..])
        {
            return Ok(length);
        }
    }
}

fn write_fragmented(stream: &mut UnixStream, bytes: &[u8]) -> io::Result<()> {
    for piece in bytes.chunks(1) {
        stream.write_all(piece)?;
        thread::sleep(Duration::from_millis(2));
    }
    Ok(())
}

fn message_empty() -> [u8; LONG_HEADER_FIXED] {
    [b'l', 1, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]
}

const PATIENCE: Duration = Duration::from_secs(3);

/// Server of one connection, which already took the greeting.
fn serve(
    server: UnixListener,
    talk: impl FnOnce(&mut UnixStream) -> io::Result<()> + Send + 'static,
) -> thread::JoinHandle<io::Result<()>> {
    thread::spawn(move || {
        let (mut stream, _) = server.accept()?;
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;
        read_greeting(&mut stream)?;
        talk(&mut stream)
    })
}

/// Checks the next line of the client.
fn expect_line(stream: &mut UnixStream, expected: &[u8]) -> io::Result<()> {
    let mut buffer = [0; 64];
    let length = read_text_line(stream, &mut buffer)?;
    if buffer.get(..length) == Some(expected) {
        Ok(())
    } else {
        Err(io::Error::other("el cliente mandó otra línea"))
    }
}

fn join_server(worker: thread::JoinHandle<io::Result<()>>) -> io::Result<()> {
    worker
        .join()
        .map_err(|_| io::Error::other("falló el servidor de prueba"))?
}

#[test]
fn authenticates_fragmented_replies_and_delivers_trailing_bytes() -> Result<(), Box<dyn Error>> {
    let (server, _folder, direction_value) = create_server()?;
    let mut connection = establish_connection(&direction_value)?;
    let worker = serve(server, |stream| {
        // the last byte of the line arrives together with a whole message
        write_fragmented(stream, b"OK 00112233445566778899aabbccddeeff\r")?;
        let mut rest = b"\n".to_vec();
        rest.extend_from_slice(&message_empty());
        stream.write_all(&rest)?;
        expect_line(stream, b"BEGIN\r\n")
    });

    let mut storage = [0; 64];
    let mut receiver = Reception::new(&mut storage);
    let upper_bound = Instant::now() + PATIENCE;
    let descriptors =
        authenticate_connection(&mut connection, 1000, false, &mut receiver, upper_bound)?;

    assert!(!descriptors);
    assert_eq!(
        receiver.current_status()?,
        StateReception::CompleteItem {
            length: LONG_HEADER_FIXED
        }
    );
    assert_eq!(receiver.first_message()?, Some(&message_empty()[..]));
    join_server(worker)?;
    Ok(())
}

#[test]
fn negotiates_descriptors_with_fragmented_responses() -> Result<(), Box<dyn Error>> {
    let (server, _folder, direction_value) = create_server()?;
    let mut connection = establish_connection(&direction_value)?;
    let worker = serve(server, |stream| {
        write_fragmented(stream, b"OK 1234abcd\r\n")?;
        expect_line(stream, b"NEGOTIATE_UNIX_FD\r\n")?;
        write_fragmented(stream, b"AGREE_UNIX_FD\r\n")?;
        expect_line(stream, b"BEGIN\r\n")
    });

    let mut storage = [0; 64];
    let mut receiver = Reception::new(&mut storage);
    let upper_bound = Instant::now() + PATIENCE;
    let descriptors =
        authenticate_connection(&mut connection, 1000, true, &mut receiver, upper_bound)?;

    assert!(descriptors);
    assert_eq!(receiver.long_accumulated(), 0);
    join_server(worker)?;
    Ok(())
}

#[test]
fn reports_connection_close_before_reply() -> Result<(), Box<dyn Error>> {
    let (server, _folder, direction_value) = create_server()?;
    let mut connection = establish_connection(&direction_value)?;
    let worker = thread::spawn(move || -> io::Result<()> {
        let (mut stream, _) = server.accept()?;
        stream.set_read_timeout(Some(Duration::from_secs(3)))?;
        read_greeting(&mut stream)
    });
    let mut storage = [0; 64];
    let mut receiver = Reception::new(&mut storage);

    let outcome = authenticate_connection(
        &mut connection,
        1000,
        false,
        &mut receiver,
        Instant::now() + Duration::from_secs(1),
    );

    assert!(matches!(
        outcome,
        Err(ErrorAuthenticationConnection::EndOfConnection)
    ));
    worker
        .join()
        .map_err(|_| io::Error::other("falló el servidor de prueba"))??;
    Ok(())
}

#[test]
fn silent_server_does_not_extend_deadline() -> Result<(), Box<dyn Error>> {
    let (server, _folder, direction_value) = create_server()?;
    let mut connection = establish_connection(&direction_value)?;
    let worker = thread::spawn(move || -> io::Result<()> {
        let (mut stream, _) = server.accept()?;
        // says nothing until the client goes away, which may be before its greeting
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        io::copy(&mut stream, &mut io::sink()).map(|_| ())
    });
    let mut storage = [0; 64];
    let mut receiver = Reception::new(&mut storage);

    let started = Instant::now();
    let deadline = started + Duration::from_millis(50);

    let outcome = authenticate_connection(&mut connection, 1000, false, &mut receiver, deadline);

    // the server had all its time, with room for a busy machine and far from a wait of a second
    assert!(Instant::now() >= deadline);
    assert!(started.elapsed() < Duration::from_millis(500));

    assert!(matches!(
        outcome,
        Err(ErrorAuthenticationConnection::TimeoutExhausted)
    ));
    drop(connection);
    worker
        .join()
        .map_err(|_| io::Error::other("falló el servidor de prueba"))??;
    Ok(())
}

#[test]
fn rejects_guid_mismatching_address() -> Result<(), Box<dyn Error>> {
    let (server, _folder, address) = create_server()?;
    let direction_value = format!("{address},guid=00112233445566778899aabbccddeeff");
    let mut connection = establish_connection(&direction_value)?;
    let worker = thread::spawn(move || -> io::Result<bool> {
        let (mut stream, _) = server.accept()?;
        stream.set_read_timeout(Some(Duration::from_secs(3)))?;
        stream.set_write_timeout(Some(Duration::from_secs(3)))?;
        read_greeting(&mut stream)?;
        stream.write_all(b"OK ffffffffffffffffffffffffffffffff\r\n")?;
        // until the client goes away nothing else may come, however late
        let mut rest = Vec::new();
        stream.read_to_end(&mut rest)?;
        Ok(rest.is_empty())
    });
    let mut storage = [0; 64];
    let mut receiver = Reception::new(&mut storage);

    let outcome = authenticate_connection(
        &mut connection,
        1000,
        false,
        &mut receiver,
        Instant::now() + Duration::from_secs(1),
    );

    assert!(matches!(
        outcome,
        Err(ErrorAuthenticationConnection::GuidNoMatches)
    ));
    drop(connection);
    assert!(
        worker
            .join()
            .map_err(|_| io::Error::other("falló el servidor de prueba"))??
    );
    Ok(())
}
