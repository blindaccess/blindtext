//! Internal channel diagnostic: opens no devices and starts no capture.

#![forbid(unsafe_code)]

use std::{ffi::OsString, path::PathBuf, process::ExitCode};

#[cfg(target_os = "linux")]
mod audio_channel;
#[cfg(any(test, target_os = "linux"))]
mod protocol;

fn main() -> ExitCode {
    let Some((socket_path, session)) = call_arguments(std::env::args_os()) else {
        return ExitCode::from(2);
    };
    #[cfg(target_os = "linux")]
    {
        ExitCode::from(
            linux::inspect_state(&socket_path, session)
                .err()
                .unwrap_or(0),
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (socket_path, session);
        ExitCode::from(2)
    }
}

/// Reads the flag, the path of the channel and the session, and nothing else.
fn call_arguments(
    mut call_arguments: impl Iterator<Item = OsString>,
) -> Option<(PathBuf, [u8; 16])> {
    call_arguments.next()?;
    if call_arguments.next()? != "--comprobar-canal" {
        return None;
    }
    let socket_path = call_arguments.next()?;
    let session = call_arguments.next()?;
    if socket_path.is_empty() || call_arguments.next().is_some() {
        return None;
    }
    Some((
        PathBuf::from(socket_path),
        session_bytes(session.to_str()?)?,
    ))
}

/// Reads the sixteen bytes of a session, written with two digits each.
fn session_bytes(session: &str) -> Option<[u8; 16]> {
    let hex = session.as_bytes();
    if hex.len() != 32 {
        return None;
    }
    let mut bytes = [0; 16];
    let (pairs, _) = hex.as_chunks::<2>();
    for (destination, couple) in bytes.iter_mut().zip(pairs) {
        *destination = digit_hex(couple[0])? * 16 + digit_hex(couple[1])?;
    }
    Some(bytes)
}

fn digit_hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use crate::{
        audio_channel::{Channel, ErrorChannel},
        protocol::WireFrame,
    };
    use ffi_linux::{InterestSocket, SocketUnix, wait_socket};
    use std::{
        os::fd::{AsFd, BorrowedFd},
        path::Path,
        time::{Duration, Instant},
    };

    // SocketUnix already owns the descriptor; the wrapper only adapts its borrow to AsFd.
    struct SocketDiagnostic(SocketUnix);
    impl AsFd for SocketDiagnostic {
        fn as_fd(&self) -> BorrowedFd<'_> {
            self.0.as_fd()
        }
    }

    // Reduce the diagnostic to its existing descriptors before the handshake.
    fn restrict_channel(socket: SocketUnix) -> rustix::io::Result<SocketUnix> {
        use rustix::process::{
            DumpableBehavior, Resource, Rlimit, set_dumpable_behavior, setrlimit,
        };

        rustix::thread::set_no_new_privs(true)?;
        set_dumpable_behavior(DumpableBehavior::NotDumpable)?;
        // poll needs a limit of one for its single entry. Descriptor zero is already occupied.
        setrlimit(
            Resource::Nofile,
            Rlimit {
                current: Some(1),
                maximum: Some(1),
            },
        )?;
        Ok(socket)
    }

    // Connect before lowering the descriptor ceiling.
    pub fn inspect_state(socket_path: &Path, session: [u8; 16]) -> Result<(), u8> {
        let upper_bound = Instant::now() + Duration::from_secs(3);
        let socket = connect(socket_path, upper_bound)?;
        let mut audio_channel = Channel::new(SocketDiagnostic(socket));
        audio_channel
            .enqueue(WireFrame::GreetingHello(session))
            .map_err(code_error)?;
        while !audio_channel.transmit().map_err(code_error)? {
            wait_until_ready(&audio_channel, InterestSocket::Writing, upper_bound)?;
        }
        wait_for_ready_session(&mut audio_channel, session, upper_bound)
    }

    // Open the restricted socket and wait until the other end takes it.
    fn connect(socket_path: &Path, upper_bound: Instant) -> Result<SocketUnix, u8> {
        let mut socket = SocketUnix::establish_connection(socket_path, upper_bound)
            .and_then(restrict_channel)
            .map_err(|_| 3)?;
        while !socket.is_connected() {
            if Instant::now() >= upper_bound {
                return Err(3);
            }
            wait_socket(socket.as_fd(), InterestSocket::Writing, upper_bound).map_err(|_| 3)?;
            socket.confirm_connection().map_err(|_| 3)?;
        }
        Ok(socket)
    }

    // Ready only correlates the session; it neither authorizes nor starts the capture.
    fn wait_for_ready_session(
        audio_channel: &mut Channel<SocketDiagnostic>,
        session: [u8; 16],
        upper_bound: Instant,
    ) -> Result<(), u8> {
        loop {
            match audio_channel.receive().map_err(code_error)? {
                Some(WireFrame::Ready(received)) if received == session => return Ok(()),
                Some(_) => return Err(4),
                None => wait_until_ready(audio_channel, InterestSocket::Reading, upper_bound)?,
            }
        }
    }

    fn wait_until_ready(
        audio_channel: &Channel<SocketDiagnostic>,
        interest: InterestSocket,
        upper_bound: Instant,
    ) -> Result<(), u8> {
        if Instant::now() >= upper_bound {
            return Err(3);
        }
        wait_socket(audio_channel.descriptor().ok_or(3)?, interest, upper_bound).map_err(|_| 3)
    }

    const fn code_error(error: ErrorChannel) -> u8 {
        match error {
            ErrorChannel::Protocol(_) => 4,
            _ => 3,
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::call_arguments;
    use std::ffi::OsString;
    #[test]
    fn arguments_require_flag_path_hex_and_no_extras() {
        let valid_state = [
            "captura_teclado",
            "--comprobar-canal",
            "/tmp/canal",
            "000102030405060708090a0B0c0D0e0F",
        ];
        let outcome = call_arguments(valid_state.map(OsString::from).into_iter());
        assert_eq!(
            outcome,
            Some((
                "/tmp/canal".into(),
                [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]
            ))
        );
        for quantity in 0..4 {
            assert!(call_arguments(valid_state[..quantity].iter().map(OsString::from)).is_none());
        }
        for (item_index, replacement) in [
            (1, "--capturar"),
            (2, ""),
            (3, ""),
            (3, "000102030405060708090a0b0c0d0e0"),
            (3, "000102030405060708090a0b0c0d0e0f00"),
            (3, "000102030405060708090a0b0c0d0e0g"),
            (3, "000102030405060708090a0b0c0d0eé"),
        ] {
            let mut project_data = valid_state.map(OsString::from);
            project_data[item_index] = replacement.into();
            assert!(call_arguments(project_data.into_iter()).is_none());
        }
        assert!(
            call_arguments(
                valid_state
                    .iter()
                    .chain(["extra"].iter())
                    .map(OsString::from)
            )
            .is_none()
        );
    }
}
