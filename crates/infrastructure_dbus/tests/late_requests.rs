//! A request that waits for space to go out ends when its time passes, and it is never sent late.

#![forbid(unsafe_code)]

#[cfg(target_os = "linux")]
mod common;

#[cfg(not(target_os = "linux"))]
#[test]
#[ignore = "the loop needs epoll, eventfd and timerfd: it requires Linux"]
fn loop_requires_linux() {}

#[cfg(target_os = "linux")]
mod linux {
    use std::error::Error;
    use std::io::Read;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::thread;
    use std::time::{Duration, Instant};

    use infrastructure_dbus::{
        ClientLoop, ConfigurationLoop, ConnectionUnix, DirectoryPath, EndRequest, ErrorCable,
        ErrorLoop, IdentifierRequest, InputConnection, LoopDbus, MessageText, ObjectDiagnostic,
        OrderBytes, Reception, ThreadLoop,
    };

    type Outcome<T> = Result<T, Box<dyn Error>>;
    const DEADLINE: Duration = Duration::from_millis(300);

    // Connect the loop to a peer of the test that reads only when it wants.
    fn connect() -> Outcome<(ThreadLoop, ClientLoop, UnixStream)> {
        // the folder goes away with the socket, also when something fails
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("late.sock");
        let server = UnixListener::bind(&path)?;
        let limit = Instant::now() + Duration::from_secs(2);
        let address = crate::common::address::unix_path_address(&path);
        let mut connection = ConnectionUnix::establish_connection(&address, limit)?;
        let (peer, _) = server.accept()?;
        assert!(connection.confirm_connection()?);
        let configuration = ConfigurationLoop {
            requests: 4096,
            orders: 64,
            bytes_message: 512,
            bytes_output: 4096,
            bytes_reception: 8192,
        };
        let mut storage = vec![0_u8; 8192];
        let input = InputConnection::new(Reception::new(&mut storage), false);
        let (thread, client) = LoopDbus::fire(configuration, connection, &input, |_| {})?;
        Ok((thread, client, peer))
    }

    // Write the call that the test sends; all of them have the same length.
    fn write_call(buffer: &mut [u8], serial: u32) -> Result<usize, ErrorCable> {
        let destination = format!("org.blindtext.{}", "Largo".repeat(40));
        let object = ObjectDiagnostic {
            destination: Some(&destination),
            path: DirectoryPath::new(b"/org/blindtext")?,
        };
        object
            .ping(buffer, OrderBytes::Small, serial)
            .map(<[u8]>::len)
    }

    fn call_length() -> Outcome<usize> {
        Ok(write_call(&mut [0; 512], 1)?)
    }

    // Send a call that nobody will answer.
    fn send(client: &mut ClientLoop, deadline: Option<Duration>) -> Result<u32, ErrorLoop> {
        client
            .send_request(0, deadline, write_call)
            .map(IdentifierRequest::serial)
    }

    // Read the serials of what has arrived, until nothing else comes for a moment.
    fn arrived(peer: &mut UnixStream) -> Outcome<Vec<u32>> {
        peer.set_read_timeout(Some(Duration::from_millis(300)))?;
        let mut storage = vec![0_u8; 16384];
        let mut reception = Reception::new(&mut storage);
        let mut serials = Vec::new();
        while let Ok(count) = peer.read(reception.space_free()) {
            reception.confirm(count)?;
            while let Some(bytes) = reception.first_message()? {
                serials.push(MessageText::decode_message(bytes)?.masthead().fixed.serial);
                reception.consume_first_message()?;
            }
            if count == 0 {
                break;
            }
        }
        Ok(serials)
    }

    #[test]
    fn a_request_that_waits_for_space_ends_in_time_and_is_not_sent_late() -> Outcome<()> {
        let (thread, mut client, mut peer) = connect()?;
        // the peer does not read, so at some point nothing else can go out
        let mut sent = Vec::new();
        while client_accepts(&mut client, &mut sent)? {}
        assert_eq!(
            count_ended(&mut client, sent.len())?,
            sent.len(),
            "every request has to end"
        );
        // all have expired: what the socket holds now is all that was accepted in time
        let frame = call_length()?;
        let accepted = usize::try_from(ffi_linux::bytes_queued(&peer)?)?;
        assert!(
            accepted > 0 && accepted < sent.len() * frame,
            "nothing waited"
        );
        // the peer reads again: only the call that had begun to go out may still be completed
        let before = arrived(&mut peer)?;
        assert_eq!(before.len(), accepted.div_ceil(frame));
        // the ones that went out in time are the first ones, without any other after them
        assert_eq!(before, sent[..before.len()]);
        let last = send(&mut client, None)?;
        assert_eq!(arrived(&mut peer)?, [last]);
        thread.stop_and_wait()?;
        Ok(())
    }

    // Wait until this many requests have ended by their deadline, and count them.
    fn count_ended(client: &mut ClientLoop, expected: usize) -> Outcome<usize> {
        let mut ended = 0;
        let limit = Instant::now() + Duration::from_secs(3);
        while ended < expected && Instant::now() < limit {
            let pickup = client.gather(|request| {
                assert_eq!(request.end_point(), EndRequest::Deadline);
            });
            ended += pickup.completed_jobs;
            if pickup.completed_jobs == 0 {
                client.wait_results(limit)?;
            }
        }
        Ok(ended)
    }

    // Send one more request, or tell that the queue has been full for a while.
    fn client_accepts(client: &mut ClientLoop, sent: &mut Vec<u32>) -> Outcome<bool> {
        for _ in 0..50 {
            match send(client, Some(DEADLINE)) {
                Ok(serial) => {
                    sent.push(serial);
                    return Ok(true);
                }
                Err(ErrorLoop::RequestsInFlight) => return Ok(false),
                Err(ErrorLoop::CommandsFull) => thread::sleep(Duration::from_millis(1)),
                Err(error) => return Err(error.into()),
            }
        }
        Ok(false)
    }
}
