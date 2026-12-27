//! D-Bus authentication over a non-blocking unix connection.

use std::io;
use std::time::Instant;

use thiserror::Error;

use crate::authentication::{
    ClientAuthentication, LONG_OUTPUT_AUTHENTICATION, ReasonFails, StateAuthentication,
};
use crate::connection::{ConnectionUnix, ErrorConnection};
use crate::direction_value::decode_guid;
use crate::faults::ErrorCable;
use crate::reception::{ErrorReception, Reception};

/// Errors when authenticating a D-Bus connection.
#[derive(Debug, Error)]
pub enum ErrorAuthenticationConnection {
    #[error("falló una operación del socket: {0}")]
    Platform(#[source] io::Error),
    #[error("se agotó el plazo absoluto de autenticación")]
    TimeoutExhausted,
    #[error("el servidor cerró la conexión durante la autenticación")]
    EndOfConnection,
    #[error("el socket aceptó cero bytes al enviar una respuesta")]
    WritingWithoutProgress,
    #[error("el estado interno produjo un rango inválido")]
    StateInternal,
    #[error("el búfer de entrada de autenticación se agotó")]
    BufferExhausted,
    #[error("el servidor terminó la autenticación con el motivo {0:?}")]
    AuthenticationFailed(ReasonFails),
    #[error("el guid recibido no es un guid d-bus válido")]
    GuidInvalid,
    #[error("el guid del servidor no coincide con la dirección")]
    GuidNoMatches,
    #[error(transparent)]
    Connection(#[from] ErrorConnection),
    #[error(transparent)]
    Protocol(#[from] ErrorCable),
    #[error(transparent)]
    Reception(#[from] ErrorReception),
}

/// Completes `EXTERNAL`, the optional descriptor negotiation, and `BEGIN`.
///
/// Uses fixed buffers on the stack. Each read and write keeps its partial progress; data that
/// follows the end of authentication in the same read is passed to `receptor`.
///
/// # Errors
/// Returns socket, protocol, reception or deadline errors. `EAGAIN` waits for availability and
/// `EINTR` retries; end of stream before the protocol completes returns `FinDeConexion`. If the
/// address declared a GUID, the server must deliver the same GUID in its `OK`.
pub fn authenticate_connection(
    connection: &mut ConnectionUnix,
    uid: u32,
    negotiate_descriptors: bool,
    receiver: &mut Reception<'_>,
    upper_bound: Instant,
) -> Result<bool, ErrorAuthenticationConnection> {
    ensure_timeout(upper_bound)?;
    confirm_connection(connection, upper_bound)?;

    let mut client = ClientAuthentication::new_item(uid, negotiate_descriptors);
    let mut output_result = [0_u8; LONG_OUTPUT_AUTHENTICATION];
    let startup_state = client.launch(&mut output_result)?;
    send_all(
        connection,
        output_result
            .get(..startup_state.written_items)
            .ok_or(ErrorAuthenticationConnection::StateInternal)?,
        upper_bound,
    )?;

    let mut input_entry = [0_u8; crate::authentication::LONG_MAXIMUM_LINE.saturating_add(2)];
    let mut long_input = 0;

    loop {
        ensure_timeout(upper_bound)?;
        let bytes_input = input_entry
            .get(..long_input)
            .ok_or(ErrorAuthenticationConnection::StateInternal)?;
        let advance = client.receive(bytes_input, &mut output_result)?;
        if advance.consumed_values > long_input {
            return Err(ErrorAuthenticationConnection::StateInternal);
        }
        input_entry.copy_within(advance.consumed_values..long_input, 0);
        long_input = long_input.saturating_sub(advance.consumed_values);

        if let StateAuthentication::FailedAttempt(reason_code) = advance.current_status {
            return Err(ErrorAuthenticationConnection::AuthenticationFailed(
                reason_code,
            ));
        }

        let finished_operation = match advance.current_status {
            StateAuthentication::Finished { descriptors } => Some(descriptors),
            _ => None,
        };
        if let Some(descriptors) = finished_operation {
            verify_guid(connection, &client)?;
            send_all(
                connection,
                output_result
                    .get(..advance.written_items)
                    .ok_or(ErrorAuthenticationConnection::StateInternal)?,
                upper_bound,
            )?;
            receiver.attach(
                input_entry
                    .get(..long_input)
                    .ok_or(ErrorAuthenticationConnection::StateInternal)?,
            )?;
            ensure_timeout(upper_bound)?;
            return Ok(descriptors);
        }

        send_all(
            connection,
            output_result
                .get(..advance.written_items)
                .ok_or(ErrorAuthenticationConnection::StateInternal)?,
            upper_bound,
        )?;

        if advance.consumed_values > 0 {
            continue;
        }

        ensure_timeout(upper_bound)?;
        let space = input_entry
            .get_mut(long_input..)
            .ok_or(ErrorAuthenticationConnection::StateInternal)?;
        if space.is_empty() {
            return Err(ErrorAuthenticationConnection::BufferExhausted);
        }
        match ffi_linux::receive_bytes(connection.as_fd(), space) {
            Ok(0) => return Err(ErrorAuthenticationConnection::EndOfConnection),
            Ok(quantity) => {
                long_input = long_input
                    .checked_add(quantity)
                    .ok_or(ErrorAuthenticationConnection::StateInternal)?;
            }
            Err(errno) => {
                let error = io::Error::from_raw_os_error(errno.raw_os_error());
                match error.kind() {
                    io::ErrorKind::Interrupted => {}
                    io::ErrorKind::WouldBlock => {
                        wait_until_ready(
                            connection,
                            ffi_linux::InterestSocket::Reading,
                            upper_bound,
                        )?;
                    }
                    _ => return Err(error_de_socket(error)),
                }
            }
        }
    }
}

fn confirm_connection(
    connection: &mut ConnectionUnix,
    upper_bound: Instant,
) -> Result<(), ErrorAuthenticationConnection> {
    while !connection.is_connected() {
        wait_until_ready(connection, ffi_linux::InterestSocket::Writing, upper_bound)?;
        ensure_timeout(upper_bound)?;
        connection.confirm_connection()?;
    }
    Ok(())
}

fn send_all(
    connection: &ConnectionUnix,
    mut project_data: &[u8],
    upper_bound: Instant,
) -> Result<(), ErrorAuthenticationConnection> {
    while !project_data.is_empty() {
        ensure_timeout(upper_bound)?;
        match ffi_linux::send_bytes(connection.as_fd(), project_data) {
            Ok(0) => return Err(ErrorAuthenticationConnection::WritingWithoutProgress),
            Ok(quantity) => {
                project_data = project_data
                    .get(quantity..)
                    .ok_or(ErrorAuthenticationConnection::StateInternal)?;
            }
            Err(errno) => {
                let error = io::Error::from_raw_os_error(errno.raw_os_error());
                match error.kind() {
                    io::ErrorKind::Interrupted => {}
                    io::ErrorKind::WouldBlock => {
                        wait_until_ready(
                            connection,
                            ffi_linux::InterestSocket::Writing,
                            upper_bound,
                        )?;
                    }
                    _ => return Err(error_de_socket(error)),
                }
            }
        }
    }
    Ok(())
}

fn wait_until_ready(
    connection: &ConnectionUnix,
    interest: ffi_linux::InterestSocket,
    upper_bound: Instant,
) -> Result<(), ErrorAuthenticationConnection> {
    ensure_timeout(upper_bound)?;
    ffi_linux::wait_socket(connection.as_fd(), interest, upper_bound)
        .map_err(|errno| error_de_socket(io::Error::from_raw_os_error(errno.raw_os_error())))
}

fn ensure_timeout(upper_bound: Instant) -> Result<(), ErrorAuthenticationConnection> {
    if Instant::now() >= upper_bound {
        Err(ErrorAuthenticationConnection::TimeoutExhausted)
    } else {
        Ok(())
    }
}

fn error_de_socket(error: io::Error) -> ErrorAuthenticationConnection {
    if error.kind() == io::ErrorKind::TimedOut {
        ErrorAuthenticationConnection::TimeoutExhausted
    } else {
        ErrorAuthenticationConnection::Platform(error)
    }
}

fn verify_guid(
    connection: &ConnectionUnix,
    client: &ClientAuthentication,
) -> Result<(), ErrorAuthenticationConnection> {
    let Some(anticipated) = connection.guid_expected() else {
        return Ok(());
    };
    let encoded = client
        .guid()
        .ok_or(ErrorAuthenticationConnection::GuidInvalid)?;
    let spoken_text =
        std::str::from_utf8(encoded).map_err(|_| ErrorAuthenticationConnection::GuidInvalid)?;
    let delivered_value =
        decode_guid(spoken_text).map_err(|_| ErrorAuthenticationConnection::GuidInvalid)?;
    if delivered_value == anticipated {
        Ok(())
    } else {
        Err(ErrorAuthenticationConnection::GuidNoMatches)
    }
}

#[cfg(all(test, target_os = "linux"))]
mod test_suite {
    use std::error::Error;
    use std::io::{self, Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use crate::connection::ConnectionUnix;
    use crate::masthead::LONG_HEADER_FIXED;
    use crate::reception::{Reception, StateReception};

    use super::{ErrorAuthenticationConnection, authenticate_connection};

    static COUNTER_PATHS: AtomicU64 = AtomicU64::new(0);
    const GREETING: &[u8] = b"\0AUTH EXTERNAL 31303030\r\n";

    fn create_server() -> io::Result<(UnixListener, PathBuf, String)> {
        let file_path = std::env::temp_dir().join(format!(
            "blindtext-autenticacion-{}-{}.sock",
            std::process::id(),
            COUNTER_PATHS.fetch_add(1, Ordering::Relaxed)
        ));
        let server = UnixListener::bind(&file_path)?;
        let path_text = file_path
            .to_str()
            .ok_or_else(|| io::Error::other("la ruta temporal no es utf-8"))?;
        let direction_value = format!("unix:path={path_text}");
        Ok((server, file_path, direction_value))
    }

    fn direction_with_guid(file_path: &std::path::Path, guid: &str) -> io::Result<String> {
        let path_text = file_path
            .to_str()
            .ok_or_else(|| io::Error::other("la ruta temporal no es utf-8"))?;
        Ok(format!("unix:path={path_text},guid={guid}"))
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
            if length >= 2
                && output_result.get(length.saturating_sub(2)..length) == Some(&b"\r\n"[..])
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

    #[test]
    fn authenticates_fragmented_replies_and_delivers_trailing_bytes() -> Result<(), Box<dyn Error>>
    {
        let (server, file_path, direction_value) = create_server()?;
        let mut connection = establish_connection(&direction_value)?;
        let worker = thread::spawn(move || -> io::Result<()> {
            let (mut stream, _) = server.accept()?;
            stream.set_read_timeout(Some(Duration::from_secs(3)))?;
            stream.set_write_timeout(Some(Duration::from_secs(3)))?;
            read_greeting(&mut stream)?;

            let mut response = [0_u8; 53];
            let text_line = b"OK 00112233445566778899aabbccddeeff\r\n";
            response
                .get_mut(..text_line.len())
                .ok_or_else(|| io::Error::other("respuesta fuera de rango"))?
                .copy_from_slice(text_line);
            response
                .get_mut(text_line.len()..)
                .ok_or_else(|| io::Error::other("respuesta fuera de rango"))?
                .copy_from_slice(&message_empty());
            let fragment_final = text_line.len().saturating_sub(1);
            write_fragmented(
                &mut stream,
                response
                    .get(..fragment_final)
                    .ok_or_else(|| io::Error::other("respuesta fuera de rango"))?,
            )?;
            stream.write_all(
                response
                    .get(fragment_final..)
                    .ok_or_else(|| io::Error::other("respuesta fuera de rango"))?,
            )?;

            let mut line_client = [0; 64];
            let length = read_text_line(&mut stream, &mut line_client)?;
            if line_client.get(..length) == Some(&b"BEGIN\r\n"[..]) {
                Ok(())
            } else {
                Err(io::Error::other("faltó BEGIN"))
            }
        });

        let mut storage = [0; 64];
        let mut receiver = Reception::new_instance(&mut storage);
        let descriptors = authenticate_connection(
            &mut connection,
            1000,
            false,
            &mut receiver,
            Instant::now() + Duration::from_secs(3),
        )?;

        assert!(!descriptors);
        assert_eq!(
            receiver.current_status()?,
            StateReception::CompleteItem {
                length: LONG_HEADER_FIXED
            }
        );
        assert_eq!(receiver.first_message()?, Some(&message_empty()[..]));
        worker
            .join()
            .map_err(|_| io::Error::other("falló el servidor de prueba"))??;
        std::fs::remove_file(file_path)?;
        Ok(())
    }

    #[test]
    fn negotiates_descriptors_with_fragmented_responses() -> Result<(), Box<dyn Error>> {
        let (server, file_path, direction_value) = create_server()?;
        let mut connection = establish_connection(&direction_value)?;
        let worker = thread::spawn(move || -> io::Result<()> {
            let (mut stream, _) = server.accept()?;
            stream.set_read_timeout(Some(Duration::from_secs(3)))?;
            stream.set_write_timeout(Some(Duration::from_secs(3)))?;
            read_greeting(&mut stream)?;
            write_fragmented(&mut stream, b"OK 1234abcd\r\n")?;

            let mut line_client = [0; 64];
            let length = read_text_line(&mut stream, &mut line_client)?;
            if line_client.get(..length) != Some(&b"NEGOTIATE_UNIX_FD\r\n"[..]) {
                return Err(io::Error::other("faltó NEGOTIATE_UNIX_FD"));
            }

            write_fragmented(&mut stream, b"AGREE_UNIX_FD\r\n")?;
            let length = read_text_line(&mut stream, &mut line_client)?;
            if line_client.get(..length) == Some(&b"BEGIN\r\n"[..]) {
                Ok(())
            } else {
                Err(io::Error::other("faltó BEGIN"))
            }
        });

        let mut storage = [0; 64];
        let mut receiver = Reception::new_instance(&mut storage);
        let descriptors = authenticate_connection(
            &mut connection,
            1000,
            true,
            &mut receiver,
            Instant::now() + Duration::from_secs(3),
        )?;

        assert!(descriptors);
        assert_eq!(receiver.long_accumulated(), 0);
        worker
            .join()
            .map_err(|_| io::Error::other("falló el servidor de prueba"))??;
        std::fs::remove_file(file_path)?;
        Ok(())
    }

    #[test]
    fn reports_connection_close_before_reply() -> Result<(), Box<dyn Error>> {
        let (server, file_path, direction_value) = create_server()?;
        let mut connection = establish_connection(&direction_value)?;
        let worker = thread::spawn(move || -> io::Result<()> {
            let (mut stream, _) = server.accept()?;
            stream.set_read_timeout(Some(Duration::from_secs(3)))?;
            read_greeting(&mut stream)
        });
        let mut storage = [0; 64];
        let mut receiver = Reception::new_instance(&mut storage);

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
        std::fs::remove_file(file_path)?;
        Ok(())
    }

    #[test]
    fn silent_server_does_not_extend_deadline() -> Result<(), Box<dyn Error>> {
        let (server, file_path, direction_value) = create_server()?;
        let mut connection = establish_connection(&direction_value)?;
        let worker = thread::spawn(move || -> io::Result<()> {
            let (mut stream, _) = server.accept()?;
            stream.set_read_timeout(Some(Duration::from_secs(3)))?;
            read_greeting(&mut stream)?;
            thread::sleep(Duration::from_millis(100));
            Ok(())
        });
        let mut storage = [0; 64];
        let mut receiver = Reception::new_instance(&mut storage);

        let outcome = authenticate_connection(
            &mut connection,
            1000,
            false,
            &mut receiver,
            Instant::now() + Duration::from_millis(10),
        );

        assert!(matches!(
            outcome,
            Err(ErrorAuthenticationConnection::TimeoutExhausted)
        ));
        worker
            .join()
            .map_err(|_| io::Error::other("falló el servidor de prueba"))??;
        std::fs::remove_file(file_path)?;
        Ok(())
    }

    #[test]
    fn rejects_guid_mismatching_address() -> Result<(), Box<dyn Error>> {
        let (server, file_path, _) = create_server()?;
        let direction_value = direction_with_guid(&file_path, "00112233445566778899aabbccddeeff")?;
        let mut connection = establish_connection(&direction_value)?;
        let worker = thread::spawn(move || -> io::Result<bool> {
            let (mut stream, _) = server.accept()?;
            stream.set_read_timeout(Some(Duration::from_secs(3)))?;
            stream.set_write_timeout(Some(Duration::from_secs(3)))?;
            read_greeting(&mut stream)?;
            stream.write_all(b"OK ffffffffffffffffffffffffffffffff\r\n")?;
            stream.set_read_timeout(Some(Duration::from_millis(50)))?;
            let mut data_record = [0; 1];
            match stream.read(&mut data_record) {
                Ok(0) => Ok(true),
                Ok(_) => Ok(false),
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    Ok(true)
                }
                Err(error) => Err(error),
            }
        });
        let mut storage = [0; 64];
        let mut receiver = Reception::new_instance(&mut storage);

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
        assert!(
            worker
                .join()
                .map_err(|_| io::Error::other("falló el servidor de prueba"))??
        );
        std::fs::remove_file(file_path)?;
        Ok(())
    }
}
