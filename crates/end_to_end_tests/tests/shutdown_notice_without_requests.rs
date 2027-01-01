//! the results descriptor wakes up when the peer closes, without requests or prior notices. native
//! linux test against a local socket, without authentication or d-bus daemon.

#![cfg(target_os = "linux")]
#![forbid(unsafe_code)]

#[path = "../../infrastructure_dbus/tests/common/address.rs"]
mod address;

use std::error::Error;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use ffi_linux::WaitEpoll;
use infrastructure_dbus::{
    ConfigurationLoop, ConnectionUnix, InputConnection, LoopDbus, ReasonEnd, Reception,
};

type Outcome<T> = Result<T, Box<dyn Error>>;
const TOKEN_RESULTS: u64 = 71;
const TIMEOUT: Duration = Duration::from_secs(5);
static COUNTER: AtomicU64 = AtomicU64::new(0);

/// keeps the path's cleanup even if an opening returns an error.
struct PathSocket(PathBuf);

impl Drop for PathSocket {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn connect_pair() -> Outcome<(ConnectionUnix, UnixStream)> {
    let socket_path = std::env::temp_dir().join(format!(
        "blindtext-cierre-sin-pedidos-{}-{}.sock",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    // same public path as infraestructura_dbus/tests/lazo_local.rs.
    let server = UnixListener::bind(&socket_path)?;
    let socket_path = PathSocket(socket_path);
    let direction_value = address::unix_path_address(&socket_path.0);
    let mut connection =
        ConnectionUnix::establish_connection(&direction_value, Instant::now() + TIMEOUT)?;
    let (peer, _) = server.accept()?;
    assert!(connection.confirm_connection()?);
    // already connected, no socket names remain during the wait.
    drop(server);
    drop(socket_path);
    Ok((connection, peer))
}

/// Waits until the results descriptor wakes up, and nothing else does.
fn wait_results(wait_period: &mut WaitEpoll) -> Outcome<()> {
    let limit = Instant::now() + TIMEOUT;
    loop {
        let left = limit
            .checked_duration_since(Instant::now())
            .ok_or_else(|| std::io::Error::other("dbus.test_cierre_sin_aviso"))?;
        let ready = wait_period.wait_until_ready(Some(left))?;
        // epoll may return empty due to an interruption: the absolute limit is never renewed.
        if !ready.is_empty() {
            assert!(ready.iter().all(|event| event.token == TOKEN_RESULTS));
            assert!(ready.iter().any(|event| event.reading));
            return Ok(());
        }
    }
}

#[test]
fn shutdown_without_requests_wakes_clean_result_descriptor() -> Outcome<()> {
    let (connection, peer) = connect_pair()?;
    let configuration = ConfigurationLoop {
        requests: 1,
        orders: 1,
        bytes_message: 256,
        bytes_output: 1024,
        bytes_reception: 4096,
    };
    let mut storage = [0_u8; 4096];
    let input_entry = InputConnection::new(Reception::new(&mut storage), false);
    let (threadlet, mut client) = LoopDbus::fire(configuration, connection, &input_entry, |_| {
        panic!("dbus.test_senal_sin_datos_del_peer");
    })?;
    let mut wait_period = WaitEpoll::new()?;
    wait_period.add_to_end(client.descriptor_results(), TOKEN_RESULTS, false)?;

    // there was no hello, rpc, orders or signals; the initial notification must be empty.
    assert_eq!(client.requests_in_flight(), 0);
    assert_eq!(wait_period.wait_until_ready(Some(Duration::ZERO))?, []);
    assert!(!client.consume_notice()?);
    let starting = client.gather(|_| panic!("dbus.test_resultado_antes_del_cierre"));
    assert_eq!(starting.completed_jobs, 0);
    assert!(!starting.closed_item);
    assert_eq!(wait_period.wait_until_ready(Some(Duration::ZERO))?, []);

    drop(peer);
    wait_results(&mut wait_period)?;

    // clean up before collecting, as the descriptor_resultados contract requires.
    assert!(client.consume_notice()?);
    // the notice represents closing even when there is no result to deliver.
    let finished_session = client.gather(|_| panic!("dbus.test_resultado_sin_pedido"));
    assert_eq!(finished_session.completed_jobs, 0);
    assert!(finished_session.closed_item);
    assert_eq!(client.requests_in_flight(), 0);
    assert_eq!(wait_period.wait_until_ready(Some(Duration::ZERO))?, []);

    // closed confirms that the loop released the producer before waking the client. waiting joins
    // the thread; its api and drop do not promise a hard join deadline. on a previous error, drop
    // requests a stop and joins exclusively this own thread.
    assert_eq!(threadlet.wait_until_ready()?, ReasonEnd::ConnectionClosed);
    Ok(())
}
